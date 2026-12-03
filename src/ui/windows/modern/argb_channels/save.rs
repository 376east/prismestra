use super::*;
use crate::{
    devices::openrgb::valid_hash,
    transport::openrgb::{ConfirmedZoneSize, ZoneChannel, ZoneSizeRequest, ZoneSizeWriter},
};

pub(in super::super) struct Request {
    pub device: String,
    pub request: u32,
    pub revision: String,
    pub zone: usize,
    pub leds: usize,
}

struct Offer {
    device: String,
    context: u64,
    target: Target,
    revision: String,
    inventory: ChannelInventory,
    writer: ZoneSizeWriter,
}

struct PendingSave {
    request: Request,
    context: u64,
    target: Target,
    worker: JoinHandle<Result<ConfirmedZoneSize, String>>,
}

struct DiscoveryReadback {
    device: String,
    context: u64,
    target: Target,
    topology: String,
}

#[derive(Default)]
pub(in super::super) struct Session {
    revision: u64,
    offer: Option<Offer>,
    pending: Option<PendingSave>,
    discovery_readback: Option<DiscoveryReadback>,
}

impl Session {
    pub(super) fn invalidate(&mut self) {
        self.offer = None;
    }

    pub(super) fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn inventory(
        &mut self,
        device: String,
        request: u32,
        context: u64,
        target: Target,
        inventory: ChannelInventory,
        writer: Option<ZoneSizeWriter>,
    ) -> Value {
        // A setupRef can outlive a protected Save. Only its own confirmed map
        // can supersede the discovery snapshot, and it still requires this SDK read.
        let accepted = self
            .discovery_readback
            .as_ref()
            .filter(|saved| {
                saved.device == device && saved.context == context && saved.target == target
            })
            .map_or_else(
                || target.accepts_topology(&inventory.topology),
                |saved| saved.topology == inventory.topology,
            );
        let reason = if !valid_hash(&inventory.topology) || !accepted {
            Some("inventoryChanged")
        } else if writer.is_none() {
            Some("backendUnavailable")
        } else if !inventory.channels.iter().any(ZoneChannel::can_save) {
            Some("unsupportedTopology")
        } else {
            None
        };
        let writable = reason.is_none();
        let mut channels = json!(inventory.channels);
        if let Some(items) = channels.as_array_mut() {
            for (item, channel) in items.iter_mut().zip(&inventory.channels) {
                item["canSave"] = json!(writable && channel.can_save());
            }
        }
        let topology = inventory.topology.clone();
        self.offer = writer.filter(|_| writable).map(|writer| {
            self.revision = self.revision.wrapping_add(1);
            Offer {
                device: device.clone(),
                context,
                target,
                revision: self.revision.to_string(),
                inventory,
                writer,
            }
        });
        json!({
            "kind":"argb_channels","device":device,"request":request,"status":"ready",
            "channels":channels,"topology":topology,"writable":writable,"reason":reason,
            "revision":self.offer.as_ref().map(|offer| &offer.revision),
        })
    }

    fn admit(
        &mut self,
        request: &Request,
        context: u64,
        target: &Target,
    ) -> Result<(ZoneSizeRequest, ZoneSizeWriter), String> {
        if self.pending() {
            return Err("Настройка канала уже сохраняется.".into());
        }
        let offer = self
            .offer
            .as_ref()
            .filter(|offer| {
                offer.device == request.device
                    && offer.revision == request.revision
                    && offer.context == context
                    && &offer.target == target
            })
            .ok_or("Запрос устарел или запись недоступна. Откройте настройки снова.")?;
        let zone_id = request.zone.to_string();
        let zone = offer
            .inventory
            .channels
            .iter()
            .find(|zone| zone.id == zone_id)
            .filter(|zone| zone.can_save() && (zone.min..=zone.max).contains(&request.leds))
            .ok_or("Выбранный канал или число LED недоступны для сохранения.")?;
        let operation = ZoneSizeRequest {
            controller: target.identity().to_owned(),
            expected_topology: offer.inventory.topology.clone(),
            zone: request.zone,
            leds: request.leds,
            min: zone.min,
            max: zone.max,
        };
        Ok((operation, self.offer.take().unwrap().writer))
    }

    fn finish(
        &mut self,
        request: &Request,
        context: u64,
        target: Target,
        result: Result<ConfirmedZoneSize, String>,
    ) -> Value {
        if matches!(target, Target::Discovered { .. })
            && let Ok(confirmed) = &result
            && confirms_request(request, confirmed)
            && confirmed.controller == target.identity()
        {
            self.discovery_readback = Some(DiscoveryReadback {
                device: request.device.clone(),
                context,
                target,
                topology: confirmed.topology.clone(),
            });
        }
        reply(request, result)
    }
}

fn apply(writer: ZoneSizeWriter, operation: ZoneSizeRequest) -> Result<ConfirmedZoneSize, String> {
    let previous = operation.expected_topology.clone();
    let controller = operation.controller.clone();
    let confirmed = writer(operation)?;
    if confirmed.controller != controller || confirmed.topology == previous {
        return Err("OpenRGB не подтвердил новую топологию выбранного контроллера.".into());
    }
    Ok(confirmed)
}

fn confirms_request(request: &Request, confirmed: &ConfirmedZoneSize) -> bool {
    confirmed.zone == request.zone
        && confirmed.leds == request.leds
        && valid_hash(&confirmed.topology)
}

fn reply(request: &Request, result: Result<ConfirmedZoneSize, String>) -> Value {
    let result = result.and_then(|confirmed| {
        if confirms_request(request, &confirmed) {
            Ok(confirmed)
        } else {
            Err("OpenRGB не подтвердил новый размер выбранного канала.".into())
        }
    });
    match result {
        Ok(confirmed) => json!({
            "kind":"argb_channel_saved","device":request.device,"request":request.request,
            "revision":request.revision,"status":"saved","topology":confirmed.topology,
            "zone":confirmed.zone,"leds":confirmed.leds,
        }),
        Err(message) => json!({
            "kind":"argb_channel_saved","device":request.device,"request":request.request,
            "revision":request.revision,"status":"failed","message":message,"refresh":true,
        }),
    }
}

pub(in super::super) fn request(state: &State, request: Request) -> Result<(), String> {
    if state.modern_session.try_borrow().ok().is_some_and(|slot| {
        slot.as_ref()
            .and_then(|session| session.argb_save.pending.as_ref())
            .is_some_and(|job| {
                job.request.request == request.request
                    && job.request.device == request.device
                    && job.request.revision == request.revision
            })
    }) {
        return Ok(());
    }
    let result = (|| {
        let slot = state.app.try_borrow().map_err(|_| "Редактор занят")?;
        let app = slot.as_ref().ok_or("Нет сессии")?;
        if busy(app) || app.editor_dirty {
            return Err("Завершите текущую операцию или правки свойств.".into());
        }
        let current = target(app, &request.device).ok_or("Выбранный выход изменился.")?;
        let mut slot = state
            .modern_session
            .try_borrow_mut()
            .map_err(|_| "Интерфейс занят")?;
        let session = slot.as_mut().ok_or("Нет интерфейса")?;
        let context = app.context_revision;
        let (operation, writer) = session.argb_save.admit(&request, context, &current)?;
        Ok((operation, writer, context, current))
    })();
    let (operation, writer, context, target) = match result {
        Ok(value) => value,
        Err(message) => return send(state, &reply(&request, Err(message))),
    };
    let worker = std::thread::Builder::new()
        .name("openrgb-argb-save".into())
        .spawn(move || apply(writer, operation));
    match worker {
        Ok(worker) => {
            let mut slot = state.modern_session.borrow_mut();
            slot.as_mut().unwrap().argb_save.pending = Some(PendingSave {
                request,
                context,
                target,
                worker,
            });
            Ok(())
        }
        Err(_) => send(
            state,
            &reply(
                &request,
                Err("Не удалось запустить сохранение канала.".into()),
            ),
        ),
    }
}

pub(in super::super) fn maintain(state: &State) {
    let worker = {
        let Ok(mut slot) = state.modern_session.try_borrow_mut() else {
            return;
        };
        let Some(session) = slot.as_mut() else { return };
        if !session
            .argb_save
            .pending
            .as_ref()
            .is_some_and(|job| job.worker.is_finished())
        {
            return;
        }
        session.argb_save.pending.take().unwrap()
    };
    let PendingSave {
        request,
        context,
        target,
        worker,
    } = worker;
    let result = worker
        .join()
        .unwrap_or_else(|_| Err("Сохранение прервано. Проверьте текущий размер канала.".into()));
    let response = {
        let mut slot = state.modern_session.borrow_mut();
        let Some(session) = slot.as_mut() else {
            return;
        };
        session.argb_save.finish(&request, context, target, result)
    };
    let _ = send(state, &response);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn binding() -> Binding {
        Binding::OpenRgb {
            endpoint: "127.0.0.1:6742".parse().unwrap(),
            identity: "a".repeat(64),
            topology: "b".repeat(64),
        }
    }

    fn inventory() -> ChannelInventory {
        ChannelInventory {
            topology: "c".repeat(64),
            channels: [
                (0, 0, "manual"),
                (1, 16, "manual"),
                (2, 1, "autoUnsupported"),
            ]
            .into_iter()
            .map(|(id, leds, mode)| ZoneChannel {
                id: id.to_string(),
                label: format!("Channel {id}"),
                leds,
                mode,
                min: 1,
                max: 32,
                empty_manual: id == 0,
            })
            .collect(),
        }
    }

    #[test]
    fn discovered_controller_with_zero_leds_uses_the_same_one_shot_writer() {
        let reference = "argb-discovery:fixture";
        let target = Target::Discovered {
            identity: "a".repeat(64),
            topology: "c".repeat(64),
        };
        let request = |revision: &str| Request {
            device: reference.into(),
            request: 17,
            revision: revision.into(),
            zone: 0,
            leds: 27,
        };
        let inventory = || {
            let mut snapshot = inventory();
            snapshot.channels.truncate(1);
            snapshot
        };
        let writer: ZoneSizeWriter = Arc::new(|message| {
            assert_eq!(message.controller, "a".repeat(64));
            assert_eq!(message.expected_topology, "c".repeat(64));
            assert_eq!(
                (message.zone, message.leds, message.min, message.max),
                (0, 27, 1, 32)
            );
            Ok(ConfirmedZoneSize {
                controller: message.controller,
                topology: "d".repeat(64),
                zone: message.zone,
                leds: message.leds,
            })
        });
        let mut session = Session::default();
        let unavailable =
            session.inventory(reference.into(), 15, 9, target.clone(), inventory(), None);
        assert_eq!(unavailable["reason"], "backendUnavailable");
        assert!(unavailable["revision"].is_null());

        let mut unsupported = inventory();
        unsupported.channels[0].empty_manual = false;
        let unavailable = session.inventory(
            reference.into(),
            15,
            9,
            target.clone(),
            unsupported,
            Some(writer.clone()),
        );
        assert_eq!(unavailable["reason"], "unsupportedTopology");
        assert!(unavailable["revision"].is_null());

        let ready = session.inventory(
            reference.into(),
            16,
            9,
            target.clone(),
            inventory(),
            Some(writer.clone()),
        );
        assert_eq!(ready["channels"][0]["canSave"], true);
        let command = request(ready["revision"].as_str().unwrap());
        assert!(session.admit(&command, 10, &target).is_err());
        assert!(
            session
                .admit(&command, 9, &Target::Bound(binding()))
                .is_err()
        );
        let (operation, authorized_writer) = session.admit(&command, 9, &target).unwrap();
        assert!(session.admit(&command, 9, &target).is_err());
        let confirmed = reply(&command, apply(authorized_writer, operation));
        assert_eq!(confirmed["device"], reference);
        assert_eq!(confirmed["status"], "saved");
        assert_eq!(confirmed["leds"], 27);

        let mut refreshed = inventory();
        refreshed.topology = "d".repeat(64);
        refreshed.channels[0].leds = 27;
        let changed = session.inventory(reference.into(), 18, 9, target, refreshed, Some(writer));
        assert_eq!(changed["reason"], "inventoryChanged");
        assert_eq!(changed["channels"][0]["leds"], 27);
        assert_eq!(changed["channels"][0]["canSave"], false);
        assert!(changed["revision"].is_null());
    }

    #[test]
    fn reopen_discovered_argb_accepts_only_the_same_confirmed_readback_with_a_fresh_writer() {
        let reference = "argb-discovery:fixture";
        let target = Target::Discovered {
            identity: "a".repeat(64),
            topology: "c".repeat(64),
        };
        let before = || {
            let mut snapshot = inventory();
            snapshot.channels[1].leds = 0;
            snapshot.channels[1].empty_manual = true;
            snapshot
        };
        let after = || {
            let mut snapshot = before();
            snapshot.topology = "d".repeat(64);
            snapshot.channels[0].leds = 8;
            snapshot.channels[0].empty_manual = false;
            snapshot
        };
        let writer: ZoneSizeWriter = Arc::new(|message| {
            Ok(ConfirmedZoneSize {
                controller: message.controller,
                topology: "d".repeat(64),
                zone: message.zone,
                leds: message.leds,
            })
        });
        let mut session = Session::default();
        let ready = session.inventory(
            reference.into(),
            16,
            9,
            target.clone(),
            before(),
            Some(writer.clone()),
        );
        let old = Request {
            device: reference.into(),
            request: 17,
            revision: ready["revision"].as_str().unwrap().into(),
            zone: 0,
            leds: 8,
        };
        let (operation, authorized_writer) = session.admit(&old, 9, &target).unwrap();
        let confirmed = apply(authorized_writer, operation).unwrap();
        let failed_readback = ConfirmedZoneSize {
            controller: confirmed.controller.clone(),
            topology: confirmed.topology.clone(),
            zone: confirmed.zone,
            leds: 7,
        };
        assert_eq!(
            session.finish(&old, 9, target.clone(), Ok(failed_readback))["status"],
            "failed"
        );
        let unconfirmed = session.inventory(
            reference.into(),
            18,
            9,
            target.clone(),
            after(),
            Some(writer.clone()),
        );
        assert_eq!(unconfirmed["reason"], "inventoryChanged");
        assert_eq!(
            session.finish(&old, 9, target.clone(), Ok(confirmed))["status"],
            "saved"
        );

        let missing_writer =
            session.inventory(reference.into(), 18, 9, target.clone(), after(), None);
        assert_eq!(missing_writer["reason"], "backendUnavailable");
        for (reference, context, current) in [
            (reference, 10, after()),
            ("argb-discovery:another", 9, after()),
            (reference, 9, before()),
        ] {
            let stale = session.inventory(
                reference.into(),
                19,
                context,
                target.clone(),
                current,
                Some(writer.clone()),
            );
            assert_eq!(stale["reason"], "inventoryChanged");
            assert!(stale["revision"].is_null());
        }
        let mut mismatched = after();
        mismatched.topology = "e".repeat(64);
        let stale = session.inventory(
            reference.into(),
            20,
            9,
            target.clone(),
            mismatched,
            Some(writer.clone()),
        );
        assert_eq!(stale["reason"], "inventoryChanged");
        let reread = session.inventory(
            reference.into(),
            21,
            9,
            target.clone(),
            after(),
            Some(writer),
        );
        assert_eq!(reread["writable"], true);
        assert_eq!(reread["channels"][0]["canSave"], false);
        assert_eq!(reread["channels"][1]["canSave"], true);
        assert!(session.admit(&old, 9, &target).is_err());
        let next = Request {
            zone: 1,
            revision: reread["revision"].as_str().unwrap().into(),
            ..old
        };
        let (operation, _) = session.admit(&next, 9, &target).unwrap();
        assert_eq!(operation.expected_topology, "d".repeat(64));
    }

    #[test]
    fn new_template_bridge_requires_owned_revision_and_observed_size() {
        let binding = Target::Bound(binding());
        let mut session = Session::default();
        let initial = session.inventory("board".into(), 5, 9, binding.clone(), inventory(), None);
        assert_eq!(initial["writable"], false);
        assert!(initial["revision"].is_null());

        let writer: ZoneSizeWriter = Arc::new(|message| {
            assert_eq!(
                message,
                ZoneSizeRequest {
                    controller: "a".repeat(64),
                    expected_topology: "c".repeat(64),
                    leds: 27,
                    zone: 0,
                    min: 1,
                    max: 32,
                }
            );
            Ok(ConfirmedZoneSize {
                controller: "a".repeat(64),
                topology: "d".repeat(64),
                zone: 0,
                leds: 27,
            })
        });
        let ready = session.inventory(
            "board".into(),
            6,
            9,
            binding.clone(),
            inventory(),
            Some(writer),
        );
        assert_eq!(ready["writable"], true);
        for (index, enabled) in [true, false, false].into_iter().enumerate() {
            assert_eq!(ready["channels"][index]["canSave"], enabled);
        }
        let revision = ready["revision"].as_str().unwrap();
        let command = |device, revision, zone, leds| Request {
            device: String::from(device),
            request: 7,
            revision: String::from(revision),
            zone,
            leds,
        };
        assert!(
            session
                .admit(&command("neighbor", revision, 0, 27), 9, &binding)
                .is_err()
        );
        assert!(
            session
                .admit(&command("board", "old", 0, 27), 9, &binding)
                .is_err()
        );
        assert!(
            session
                .admit(&command("board", revision, 0, 27), 8, &binding)
                .is_err()
        );
        assert!(
            session
                .admit(&command("board", revision, 0, 33), 9, &binding)
                .is_err()
        );
        assert!(
            session
                .admit(&command("board", revision, 1, 27), 9, &binding)
                .is_err()
        );
        assert!(
            session
                .admit(&command("board", revision, 2, 27), 9, &binding)
                .is_err()
        );
        let requested = command("board", revision, 0, 27);
        let (operation, writer) = session.admit(&requested, 9, &binding).unwrap();
        let confirmed = reply(&requested, apply(writer, operation));
        assert_eq!(confirmed["status"], "saved");
        assert_eq!(confirmed["revision"], revision);
        assert_eq!(confirmed["topology"], "d".repeat(64));
        assert!(session.admit(&requested, 9, &binding).is_err());

        let wrong_size = ConfirmedZoneSize {
            controller: "a".repeat(64),
            topology: "d".repeat(64),
            zone: 0,
            leds: 28,
        };
        let failed = reply(&requested, Ok(wrong_size));
        assert_eq!(failed["status"], "failed");
        assert_eq!(failed["revision"], revision);
        assert_eq!(failed["refresh"], true);
    }
}
