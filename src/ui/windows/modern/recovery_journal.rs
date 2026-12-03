use super::{App, Client, State, send};
use crate::{
    app::recovery_journal::{self, Entry, KnownOutputs},
    devices::{Role, Setup},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    num::NonZeroU32,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

type Records = Option<(Vec<Entry>, bool)>;

#[derive(PartialEq, Eq)]
struct Scope {
    context: u64,
    outputs: u64,
}

impl Scope {
    fn current(app: &App) -> Self {
        Self {
            context: app.context_revision,
            outputs: app.output_runtime().output_revision(),
        }
    }

    fn capture(
        output: &Client,
        context: u64,
        wanted: Option<&str>,
    ) -> (Option<KnownOutputs>, Self) {
        output.read(|runtime| {
            let outputs = known_outputs(
                &runtime.project().setup,
                runtime.journal_output_tokens(),
                wanted,
            );
            (
                outputs,
                Self {
                    context,
                    outputs: runtime.output_revision(),
                },
            )
        })
    }
}

pub(super) struct Pending {
    request: NonZeroU32,
    scope: Scope,
    receive: Receiver<Records>,
    deadline: Instant,
    timed_out: bool,
}

impl Pending {
    fn finish(self, current: Scope, records: Records) -> Option<Value> {
        if self.timed_out {
            return None;
        }
        Some(if self.scope != current {
            reply(self.request, "stale", &[], false)
        } else if let Some((entries, truncated)) = records {
            reply(self.request, "ok", &entries, truncated)
        } else {
            reply(self.request, "unavailable", &[], false)
        })
    }
}

fn known_outputs(
    setup: &Setup,
    tokens: &BTreeMap<String, String>,
    wanted: Option<&str>,
) -> Option<KnownOutputs> {
    let mut matched = false;
    let outputs = setup
        .devices
        .iter()
        .filter(|device| matches!(device.role, Role::Canvas | Role::Ambient))
        .filter(|device| wanted.is_none_or(|id| id == device.id))
        .filter_map(|device| {
            matched = true;
            tokens
                .get(&device.id)
                .map(|token| (token.clone(), device.id.clone()))
        })
        .collect::<KnownOutputs>();
    (wanted.is_none() || matched).then_some(outputs)
}

fn reply(request: NonZeroU32, status: &str, entries: &[Entry], truncated: bool) -> Value {
    json!({"kind":"recovery_journal","request":request,"status":status,"entries":entries,"truncated":truncated})
}

pub(super) fn request(
    state: &State,
    request: NonZeroU32,
    wanted: Option<&str>,
) -> Result<(), String> {
    let captured = (|| {
        let apps = state.app.try_borrow().ok()?;
        let app = apps.as_ref()?;
        Some(Scope::capture(
            app.output_runtime(),
            app.context_revision,
            wanted,
        ))
    })();
    let Some((outputs, scope)) = captured else {
        return send(state, &reply(request, "unavailable", &[], false));
    };
    let Some(outputs) = outputs else {
        return send(state, &reply(request, "invalid_device", &[], false));
    };
    let Ok(mut sessions) = state.modern_session.try_borrow_mut() else {
        return send(state, &reply(request, "unavailable", &[], false));
    };
    let Some(session) = sessions.as_mut() else {
        drop(sessions);
        return send(state, &reply(request, "unavailable", &[], false));
    };
    if session.recovery_journal.is_some() {
        drop(sessions);
        return send(state, &reply(request, "busy", &[], false));
    }
    let (publish, receive) = mpsc::channel();
    if std::thread::Builder::new()
        .name("rgb-recovery-journal".into())
        .spawn(move || {
            let _ = publish.send(recovery_journal::read(&outputs).ok());
        })
        .is_err()
    {
        drop(sessions);
        return send(state, &reply(request, "unavailable", &[], false));
    }
    session.recovery_journal = Some(Pending {
        request,
        scope,
        receive,
        deadline: Instant::now() + Duration::from_secs(2),
        timed_out: false,
    });
    Ok(())
}

pub(super) fn maintain(state: &State) {
    let response = (|| {
        let apps = state.app.try_borrow().ok()?;
        let app = apps.as_ref()?;
        let mut sessions = state.modern_session.try_borrow_mut().ok()?;
        let session = sessions.as_mut()?;
        let pending = session.recovery_journal.as_mut()?;
        let records = match pending.receive.try_recv() {
            Ok(records) => records,
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => {
                if !pending.timed_out && Instant::now() >= pending.deadline {
                    pending.timed_out = true;
                    return Some(reply(pending.request, "unavailable", &[], false));
                }
                return None;
            }
        };
        let pending = session.recovery_journal.take()?;
        pending.finish(Scope::current(app), records)
    })();
    if let Some(response) = response {
        let _ = send(state, &response);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{
            document::Document,
            runtime::{OutputPlan, Runtime},
        },
        devices::{Binding, Canvas, Device, Driver, Point},
        ui::windows::{Options, modern::Command, project, select_output_runtime},
    };

    #[test]
    fn recovery_journal_follows_the_applied_owner_across_profile_switches() {
        let (mut project, _) = project(&Options::default()).unwrap();
        let device = String::from("rgb");
        project.setup.devices.push(Device {
            id: device.clone(),
            label: "Fixture RGB".into(),
            driver: Driver::WledDdp,
            role: Role::Canvas,
            leds: 1,
            rate_hz: 25,
            enabled: true,
        });
        project.setup.canvas.points.push(Point {
            device: device.clone(),
            led: 0,
            x: 0,
            y: 0,
        });
        project.groups.pc.push(device.clone());
        let document = Document::from_lighting(project).unwrap();
        let client = |endpoint: &str, advance: bool| {
            let mut runtime = Runtime::new(document.clone(), None).unwrap();
            if advance {
                runtime.request_outputs(OutputPlan::default()).unwrap();
                runtime.tick(0, 1_800_000_000).unwrap();
            }
            let binding = Binding::WledDdp {
                endpoint: endpoint.parse().unwrap(),
                controller: None,
            };
            let token = recovery_journal::output_token(&device, &binding).unwrap();
            runtime.register_journal_output_token(device.clone(), token.clone());
            (Client::new(runtime, false).unwrap(), token)
        };
        let (a, token_a) = client("127.0.0.1:4048", true);
        let (b, token_b) = client("127.0.0.2:4048", false);
        assert_ne!(a.output_revision(), b.output_revision());
        let revision_a = "a".repeat(40);
        let revision_b = "b".repeat(40);
        let event = |token: &str, revision: &str| {
            format!(
                "event=rgb_frame_lost v=2 pid=20 output={token} incident=20 from=2 gen=2 at_us=20 ver=0.2.4 revision={revision}"
            )
        };
        let event_a = event(&token_a, &revision_a);
        let event_b = event(&token_b, &revision_b);
        let (outputs, initial) = Scope::capture(select_output_runtime(&a, None), 10, Some(&device));
        let entry = recovery_journal::decode_fixture(&outputs.unwrap(), &event_a).unwrap();
        let prior = serde_json::to_value(&entry).unwrap();
        assert_eq!(prior["revision"], revision_a);

        // Opening B for editing keeps A as the physical owner until Apply Connections.
        let (outputs, preview) =
            Scope::capture(select_output_runtime(&b, Some(&a)), 11, Some(&device));
        assert_eq!(initial.outputs, preview.outputs);
        let outputs = outputs.unwrap();
        assert_eq!(
            recovery_journal::decode_fixture(&outputs, &event_a).as_ref(),
            Some(&entry)
        );
        assert!(recovery_journal::decode_fixture(&outputs, &event_b).is_none());

        let request = NonZeroU32::new(1).unwrap();
        let (_, receive) = mpsc::channel();
        let pending = Pending {
            request,
            scope: preview,
            receive,
            deadline: Instant::now(),
            timed_out: false,
        };
        let (outputs, applied) = Scope::capture(select_output_runtime(&b, None), 12, Some(&device));
        assert_eq!(applied.outputs, b.output_revision());
        assert_eq!(
            pending.finish(applied, Some((vec![entry], false))).unwrap(),
            reply(request, "stale", &[], false)
        );

        let outputs = outputs.unwrap();
        assert!(recovery_journal::decode_fixture(&outputs, &event_a).is_none());
        let next = recovery_journal::decode_fixture(&outputs, &event_b).unwrap();
        let next = serde_json::to_value(next).unwrap();
        assert_eq!(next["deviceId"], device);
        assert_eq!(next["revision"], revision_b);
        assert_ne!(next["incidentId"], prior["incidentId"]);
    }

    #[test]
    fn recovery_journal_ipc_filters_applied_outputs_and_keeps_correlation() {
        let command = serde_json::from_str::<Command>(
            r#"{"op":"recovery_journal","request":19,"device":"rgb"}"#,
        )
        .unwrap();
        let Command::RecoveryJournal { request, device } = command else {
            panic!("expected journal request");
        };
        assert!(
            serde_json::from_str::<Command>(r#"{"op":"recovery_journal","request":0}"#).is_err()
        );
        let device_entry = |id: &str, role, driver| Device {
            id: id.into(),
            label: id.into(),
            role,
            driver,
            leds: 1,
            rate_hz: 25,
            enabled: true,
        };
        let setup = Setup {
            version: 1,
            devices: vec![
                device_entry("rgb", Role::Canvas, Driver::OpenRgb),
                device_entry("strip", Role::Ambient, Driver::WledDdp),
                device_entry("lcd", Role::Lcd, Driver::TtLcd),
            ],
            canvas: Canvas {
                width: 1,
                height: 1,
                points: vec![],
            },
        };
        let tokens = BTreeMap::from([
            ("rgb".into(), "test-rgb".into()),
            ("strip".into(), "test-strip".into()),
        ]);
        assert_eq!(known_outputs(&setup, &tokens, None).unwrap().len(), 2);
        assert_eq!(
            known_outputs(&setup, &tokens, device.as_deref())
                .unwrap()
                .get("test-rgb")
                .unwrap(),
            "rgb"
        );
        assert!(known_outputs(&setup, &tokens, Some("lcd")).is_none());
        assert!(known_outputs(&setup, &tokens, Some("removed")).is_none());
        assert!(
            known_outputs(&setup, &BTreeMap::new(), Some("rgb"))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            reply(request, "stale", &[], false),
            json!({"kind":"recovery_journal","request":19,"status":"stale","entries":[],"truncated":false})
        );
    }
}
