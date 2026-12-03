use super::{App, State, send};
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
}

pub(super) struct Pending {
    request: NonZeroU32,
    scope: Scope,
    receive: Receiver<Records>,
    deadline: Instant,
    timed_out: bool,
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
        let output = app.output_runtime();
        let (outputs, revision) = output.read(|runtime| {
            (
                known_outputs(
                    &runtime.project().setup,
                    runtime.journal_output_tokens(),
                    wanted,
                ),
                runtime.output_revision(),
            )
        });
        Some((
            outputs,
            Scope {
                context: app.context_revision,
                outputs: revision,
            },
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
        if pending.timed_out {
            None
        } else if pending.scope != Scope::current(app) {
            Some(reply(pending.request, "stale", &[], false))
        } else if let Some((entries, truncated)) = records {
            Some(reply(pending.request, "ok", &entries, truncated))
        } else {
            Some(reply(pending.request, "unavailable", &[], false))
        }
    })();
    if let Some(response) = response {
        let _ = send(state, &response);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        devices::{Canvas, Device, Driver},
        ui::windows::modern::Command,
    };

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
