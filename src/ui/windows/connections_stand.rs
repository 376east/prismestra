//! Actual owned controls/worker/files; no native metadata or output providers.
use super::*;
use crate::runtime::output::{Cancellation, Phase, RgbDriver, WriteResult};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
fn directory(state: &State) -> Result<PathBuf, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let base = state
        .app
        .borrow()
        .as_ref()
        .ok_or("UI state is unavailable")?
        .state_dir
        .join("diagnostics/connections-stand");
    std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    for _ in 0..1024 {
        let leaf = base.join(format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        match std::fs::create_dir(&leaf) {
            Ok(()) => return Ok(leaf),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Cannot reserve connections stand directory".into())
}

pub(super) fn openrgb_controller() -> crate::transport::openrgb::ControllerInfo {
    use crate::transport::openrgb::{ControllerInfo, MatrixInfo, ZoneInfo};
    ControllerInfo {
        id: 7,
        name: "Software controller".into(),
        vendor: "Fixture".into(),
        serial: "not-hardware".into(),
        location: "software-only".into(),
        kind: "Keyboard".into(),
        leds: 3,
        led_names: vec!["a".into(), "b".into(), "c".into()],
        supports_direct: true,
        zones: vec![ZoneInfo {
            id: 0,
            name: "keys".into(),
            kind: "matrix".into(),
            leds: 3,
            reported_leds: 3,
            led_offset: 0,
            matrix: Some(MatrixInfo {
                width: 2,
                height: 2,
                led_indices: vec![Some(2), Some(0), None, Some(1)],
            }),
            reported_matrix: None,
            matrix_warning: None,
        }],
    }
}

fn apply_openrgb_review(app: &mut App) -> Result<(), String> {
    let original = app.runtime.document().clone();
    let revision = app.runtime.output_revision();
    let frame_size = app.runtime.colors().len();
    let review = app
        .apply_connections(false, None)?
        .ok_or("OpenRGB map replacement skipped review")?;
    if app.connection_switching()
        || app.runtime.pending_configuration()
        || app.runtime.output_revision() != revision
        || app.runtime.document() != &original
        || app.runtime.colors().len() != frame_size
    {
        return Err("OpenRGB map review disturbed the current configuration or frame".into());
    }
    app.apply_connections(false, Some(&review))?;
    Ok(())
}

pub(super) fn exercise_openrgb(state: &State) -> Result<(), String> {
    let root = directory(state)?;
    let (original, page, dirty, old) = {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        if a.native_lighting.is_some() {
            return Err("OpenRGB UI stand forbids native lighting".into());
        }
        let original = a.runtime.document().clone();
        let page = a.page;
        let dirty = a.dirty;
        let old = std::mem::replace(
            &mut a.connections,
            Editor::new(root.join("local.json"), Some(stand_factory())).activation(true, true),
        );
        let mut document = original.clone();
        document.lighting.setup.devices = vec![crate::devices::Device {
            id: "sdk-stand".into(),
            label: "OpenRGB fixture".into(),
            role: crate::devices::Role::Canvas,
            driver: crate::devices::Driver::OpenRgb,
            leds: 1,
            rate_hz: 25,
            enabled: true,
        }];
        document.lighting.setup.canvas = crate::devices::Canvas {
            width: 100,
            height: 80,
            points: vec![crate::devices::Point {
                device: "sdk-stand".into(),
                led: 0,
                x: 0,
                y: 0,
            }],
        };
        document.lighting.groups = crate::app::config::Groups {
            pc: vec!["sdk-stand".into()],
            door: vec![],
        };
        document.lcd.clear();
        document.ambient = Default::default();
        a.runtime
            .request_document_at(document, root.join("journal.json"))?;
        (original, page, dirty, old)
    };
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        a.page = Page::Connections;
        a.open_connections()?;
        a.layout(a.width, a.height);
        a.connections_command(SCAN, BN_CLICKED as u16)?;
    }
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        unsafe {
            SendMessageW(a.h(LIST), LB_SETCURSEL, 0, 0);
        }
        a.connections_command(LIST, LBN_SELCHANGE as u16)?;
        let revision = a.runtime.output_revision();
        a.connections_command(SAVE_BINDING, BN_CLICKED as u16)?;
        if a.runtime.output_revision() != revision
            || a.runtime.document().lighting.setup.devices[0].leds != 1
        {
            return Err("Saving OpenRGB metadata activated or changed the portable model".into());
        }
        apply_openrgb_review(a)?;
    }
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        let setup = &a.runtime.document().lighting.setup;
        if setup.devices[0].leds != 3
            || setup
                .canvas
                .points
                .iter()
                .map(|p| (p.x, p.y))
                .collect::<Vec<_>>()
                != vec![(99, 0), (99, 79), (0, 0)]
            || !a.dirty
            || a.native_lighting.is_some()
        {
            return Err(
                "OpenRGB UI did not apply exact discovered matrix through software outputs".into(),
            );
        }
        a.connections_command(REVERT_OUTPUTS, BN_CLICKED as u16)?;
    }
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        if a.runtime.document().lighting.setup.devices[0].leds != 1 {
            return Err(
                "OpenRGB UI reversion did not restore the previous document geometry".into(),
            );
        }
        apply_openrgb_review(a)?;
    }
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        let mut changed = a.runtime.document().clone();
        changed.lighting.scene.brightness = if changed.lighting.scene.brightness == 60 {
            59
        } else {
            60
        };
        changed.lighting.schedule.enabled = !changed.lighting.schedule.enabled;
        a.runtime
            .request_document_at(changed, root.join("edited.json"))?;
    }
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        let changed = a.runtime.document().clone();
        let error = a
            .connections_command(REVERT_OUTPUTS, BN_CLICKED as u16)
            .err()
            .ok_or("Revert discarded later profile edits")?;
        if !error.contains("профиль или подключения изменились")
            || a.connections.previous.is_some()
            || a.runtime.document() != &changed
            || a.runtime.pending_configuration()
        {
            return Err("Revert guard did not preserve scene/schedule edits".into());
        }
        let journal = journal_path(&a.state_dir, a.path.as_deref(), &original);
        a.runtime.request_document_at(original.clone(), journal)?;
    }
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        a.connections = old;
        a.page = page;
        a.dirty = dirty;
        a.reset_editor(0);
        a.attach_outputs()?;
        a.layout(a.width, a.height);
        if page == Page::Connections {
            a.open_connections()?;
        }
        a.show_page();
        if a.runtime.document() != &original {
            return Err("OpenRGB stand changed the original document".into());
        }
    }
    eprintln!(
        "OpenRGB UI stand PASS: read-only fixture discovery, selection, Save without activation, atomic geometry/outputs Apply and document reversion; no SDK connection or hardware outputs"
    );
    Ok(())
}
pub(super) fn exercise_home_assistant(state: &State) -> Result<(), String> {
    let root = directory(state)?;
    let (original, page, dirty, old) = {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        if a.native_lighting.is_some() {
            return Err("HA UI stand forbids native outputs".into());
        }
        let original = a.runtime.document().clone();
        let page = a.page;
        let dirty = a.dirty;
        let old = std::mem::replace(
            &mut a.connections,
            Editor::new(root.join("local.json"), Some(stand_factory())).activation(true, true),
        );
        let mut document = original.clone();
        document.lighting.setup.devices = vec![crate::devices::Device {
            id: "ha-stand".into(),
            label: "Software light".into(),
            role: crate::devices::Role::Canvas,
            driver: crate::devices::Driver::HomeAssistant,
            leds: 1,
            rate_hz: 1,
            enabled: true,
        }];
        document.lighting.setup.canvas = crate::devices::Canvas {
            width: 1,
            height: 1,
            points: vec![crate::devices::Point {
                device: "ha-stand".into(),
                led: 0,
                x: 0,
                y: 0,
            }],
        };
        document.lighting.groups = Groups {
            pc: vec!["ha-stand".into()],
            door: vec![],
        };
        document.lcd.clear();
        document.ambient = Default::default();
        a.runtime
            .request_document_at(document, root.join("journal.json"))?;
        (original, page, dirty, old)
    };
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        a.page = Page::Connections;
        a.open_connections()?;
        a.layout(a.width, a.height);
        a.set_text(ENDPOINT, "http://127.0.0.1:8123");
        a.connections_command(ENDPOINT, EN_CHANGE as u16)?;
        a.set_text(SERIAL, "fake.test-token");
        a.connections_command(SERIAL, EN_CHANGE as u16)?;
        if unsafe { SendMessageW(a.h(SERIAL), EM_GETPASSWORDCHAR, 0, 0) } != 0x2022 {
            return Err("HA token control is not masked".into());
        }
        if a.connections_command(SAVE_BINDING, BN_CLICKED as u16)
            .is_ok()
            || root.join("local.json").exists()
        {
            return Err("Unsaved token entered serializable bindings".into());
        }
        a.connections_command(SAVE_KEY, BN_CLICKED as u16)?;
        if !a.text(SERIAL).is_empty() || a.connections.stand_keys.len() != 1 {
            return Err("HA key save did not clear field/store fake-only key".into());
        }
        a.connections_command(SCAN, BN_CLICKED as u16)?;
    }
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        unsafe {
            SendMessageW(a.h(LIST), LB_SETCURSEL, 0, 0);
        }
        a.connections_command(LIST, LBN_SELCHANGE as u16)?;
        if !a.text(SERIAL).is_empty() {
            return Err("HA selection exposed a credential reference as a token".into());
        }
        let revision = a.runtime.output_revision();
        a.connections_command(SAVE_BINDING, BN_CLICKED as u16)?;
        let local = std::fs::read_to_string(root.join("local.json")).map_err(|e| e.to_string())?;
        let portable = serde_json::to_string(a.runtime.document()).map_err(|e| e.to_string())?;
        if local.contains("fake.test-token")
            || portable.contains("fake.test-token")
            || portable.contains("127.0.0.1:8123")
            || a.runtime.output_revision() != revision
        {
            return Err("HA binding save leaked a secret/endpoint or activated output".into());
        }
        a.connections_command(APPLY_OUTPUTS, BN_CLICKED as u16)?;
    }
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        if a.runtime.outputs_ready() != Ok(true) || a.native_lighting.is_some() {
            return Err("HA software Apply failed".into());
        }
        a.connections_command(REVERT_OUTPUTS, BN_CLICKED as u16)?;
    }
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        a.connections_command(REMOVE, BN_CLICKED as u16)?;
        a.connections_command(SAVE_BINDING, BN_CLICKED as u16)?;
        a.connections_command(REMOVE, BN_CLICKED as u16)?;
        a.connections_command(SAVE_BINDING, BN_CLICKED as u16)?;
        if !crate::app::lighting_outputs::Local::read_draft(
            &root.join("local.json"),
            a.runtime.document(),
        )?
        .devices
        .is_empty()
        {
            return Err("HA removed binding persisted".into());
        }
        let journal = journal_path(&a.state_dir, a.path.as_deref(), &original);
        a.runtime.request_document_at(original.clone(), journal)?;
    }
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        a.connections = old;
        a.page = page;
        a.dirty = dirty;
        a.reset_editor(0);
        a.attach_outputs()?;
        a.layout(a.width, a.height);
        if page == Page::Connections {
            a.open_connections()?;
        }
        a.show_page();
        if a.runtime.document() != &original {
            return Err("HA stand did not restore original profile".into());
        }
    }
    eprintln!(
        "Home Assistant UI stand PASS: masked key, independent fake credential save, discovery, secret-free binding save, software Apply/revert; no HTTP or Windows credential writes"
    );
    Ok(())
}

fn settle(state: &State) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let done = {
            let mut slot = state.app.borrow_mut();
            let a = slot.as_mut().unwrap();
            a.tick()?;
            !a.runtime.pending_configuration()
                && a.connections.scan.is_idle()
                && a.connections.pending.is_none()
                && !a.connections.watch_outputs
        };
        if done {
            return Ok(());
        }
        if Instant::now() >= end {
            return Err("Connections stand did not drain".into());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

const SAVE_WLED: &str = "save-wled-stand";
const SAVE_WLED_OFFLINE: &str = "WLED stand output is unreachable";

struct SaveWled(Arc<AtomicBool>);
impl RgbDriver for SaveWled {
    fn protocol(&self) -> crate::devices::Driver {
        crate::devices::Driver::WledDdp
    }
    fn leds(&self) -> usize {
        1
    }
    fn write(
        &mut self,
        _: &[crate::lighting::color::Rgb],
        _: &Cancellation,
    ) -> Result<WriteResult, String> {
        if self.0.load(Ordering::Acquire) {
            Ok(WriteResult::Retrying(
                Duration::from_secs(30),
                "WLED stand lost the output after the initial readiness check".into(),
            ))
        } else {
            Ok(WriteResult::Submitted)
        }
    }
}

fn wait_for_wled(app: &mut App, phase: Phase) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        app.runtime.refresh();
        app.poll_connection_switch();
        if !app.connection_switching()
            && app.runtime.read(|runtime| {
                runtime.host().status(SAVE_WLED).is_some_and(|status| {
                    status.phase == phase
                        && if phase == Phase::Failed {
                            status.error.as_deref() == Some(SAVE_WLED_OFFLINE)
                        } else {
                            status.submitted > 0
                        }
                })
            })
        {
            app.poll_connection_switch();
            return Ok(());
        }
        if Instant::now() >= end {
            return Err(format!("Installed Save stand did not reach {phase:?}"));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn exercise_installed_save(app: &mut App, root: &Path) -> Result<(), String> {
    use crate::{
        app::runtime::{OutputPlan, Runtime},
        devices::{Canvas, Device, Driver, Point, Role, Setup, wled},
    };

    let root = root.join("installed-save");
    let state = root.join("state");
    let path = root.join("profile.json");
    let bindings = state.join("lighting-local.json");
    std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
    let startup = Document::from_lighting(crate::app::config::Project {
        version: 1,
        setup: Setup {
            version: 1,
            devices: vec![Device {
                id: SAVE_WLED.into(),
                label: "Software WLED Save fixture".into(),
                role: Role::Canvas,
                driver: Driver::WledDdp,
                leds: 1,
                rate_hz: 25,
                enabled: true,
            }],
            canvas: Canvas {
                width: 1,
                height: 1,
                points: vec![Point {
                    device: SAVE_WLED.into(),
                    led: 0,
                    x: 0,
                    y: 0,
                }],
            },
        },
        scene: default_scene(),
        schedule: Default::default(),
        groups: Groups {
            pc: vec![SAVE_WLED.into()],
            door: vec![],
        },
    })?;
    let local = |address: std::net::Ipv4Addr, mac: &str| Local {
        version: 1,
        devices: [(
            SAVE_WLED.into(),
            Binding::WledDdp {
                endpoint: (address, 4048).into(),
                controller: Some(wled::Controller {
                    http_endpoint: format!("http://{address}"),
                    identity: format!("wled:{mac}"),
                }),
            },
        )]
        .into(),
        monitors: Default::default(),
        door_brightness: 100,
    };
    let saved_local = local("127.0.0.1".parse().unwrap(), "02aabbccddee");
    let candidate_local = local("127.0.0.2".parse().unwrap(), "02aabbccddef");
    let return_local = local("127.0.0.3".parse().unwrap(), "02aabbccddf0");
    let replacement_local = local("127.0.0.4".parse().unwrap(), "02aabbccddf1");
    startup.save(&path)?;
    std::fs::write(&bindings, serde_json::to_vec_pretty(&saved_local).unwrap())
        .map_err(|e| e.to_string())?;
    let saved = SavedPair::read(&state, &path, &startup)?;
    let startup_journal = journal_path(&state, Some(&path), &startup);
    Runtime::new(startup.clone(), Some(startup_journal.clone()))?.set_group(Target::Pc, false)?;

    let mut candidate = startup.clone();
    candidate.lighting.scene.brightness = if candidate.lighting.scene.brightness == 43 {
        44
    } else {
        43
    };
    let session_journal = state.join("session-journal.json");
    let mut runtime = Runtime::new(candidate.clone(), Some(session_journal.clone()))?;
    runtime.set_group(Target::Door, false)?;
    let offline = Arc::new(AtomicBool::new(false));
    let output = offline.clone();
    runtime.attach_rgb(
        SAVE_WLED,
        candidate_local.devices[SAVE_WLED].endpoint_keys(),
        Arc::new(move |_| Ok(Box::new(SaveWled(output.clone())))),
    )?;
    let client = Client::new(runtime, true)?;
    let old_client = std::mem::replace(&mut app.runtime, client);
    let old_state = std::mem::replace(&mut app.state_dir, state);
    let old_root = app.installed_profile_root.replace(root);
    let old_saved = app.saved_pair.replace(saved);
    let old_local = app.native_lighting.replace(candidate_local.clone());
    let old_stopped = app.stopped_lighting.take();
    let old_path = app.path.replace(path.clone());
    let old_page = std::mem::replace(&mut app.page, Page::Connections);
    let old_editor = std::mem::replace(&mut app.connections, Editor::new(bindings.clone(), None));
    let old_dirty = app.dirty;
    let old_status = app.status.clone();
    let old_captions = [PC_ON, DOOR_ON, SCHED_ON, APPLY_SCHED].map(|id| (id, app.text(id)));
    app.connections.previous = Some(Previous {
        document: startup.clone(),
        applied_document: candidate.clone(),
        applied_revision: app.runtime.output_revision(),
        awaiting_acceptance: true,
        plan: Default::default(),
        local: Some(saved_local.clone()),
        verified: None,
        stopped: None,
        location: None,
    });

    let result = (|| {
        wait_for_wled(app, Phase::Ready)?;
        if !app.connection_candidate_ready(&candidate_local)? {
            return Err("New WLED binding did not initially qualify for Save".into());
        }
        let revision = app.runtime.output_revision();
        let files = [&path, &bindings, &startup_journal, &session_journal];
        let snapshot = || {
            files
                .iter()
                .map(|path| std::fs::read(*path))
                .collect::<std::io::Result<Vec<_>>>()
                .map_err(|e| e.to_string())
        };
        let before = snapshot()?;
        offline.store(true, Ordering::Release);
        wait_for_wled(app, Phase::Connecting)?;
        if app.connection_candidate_ready(&candidate_local)? {
            return Err("WLED fixture did not lose readiness before Save".into());
        }
        for approved in [
            None,
            Some((&candidate, revision.wrapping_add(1))),
            Some((&startup, revision)),
        ] {
            if app.save_installed_profile(&path, approved).is_ok()
                || !app
                    .connections
                    .previous
                    .as_ref()
                    .unwrap()
                    .awaiting_acceptance
                || snapshot()? != before
                || crate::app::first_run::recovery_is_pending(&app.state_dir)
            {
                return Err("Unapproved WLED Save changed the installed pair or journals".into());
            }
        }
        app.save_installed_profile(&path, Some((&candidate, revision)))?;
        let document = Document::load(&path)?;
        let local = Local::read(&bindings, &document)?;
        let reopened = Runtime::new(document.clone(), Some(startup_journal.clone()))?;
        if document != candidate
            || local != candidate_local
            || app
                .connections
                .previous
                .as_ref()
                .unwrap()
                .awaiting_acceptance
            || !reopened.group_on(Target::Pc)
            || reopened.group_on(Target::Door)
            || std::fs::read(&session_journal).map_err(|e| e.to_string())? != before[3]
            || crate::app::first_run::recovery_is_pending(&app.state_dir)
        {
            return Err("Approved WLED Save did not persist the candidate and its intent".into());
        }
        let before_return = snapshot()?;
        let return_offline = Arc::new(AtomicBool::new(false));
        let replacement_offline = Arc::new(AtomicBool::new(false));
        let outputs = [
            (
                return_local.devices[SAVE_WLED].clone(),
                return_offline.clone(),
            ),
            (
                replacement_local.devices[SAVE_WLED].clone(),
                replacement_offline.clone(),
            ),
        ];
        app.connections.activation = Some(Activation {
            native: true,
            factory: Arc::new(move |local, _, _| {
                let (_, output) = outputs
                    .iter()
                    .find(|(binding, _)| binding == &local.devices[SAVE_WLED])
                    .ok_or("Unexpected WLED stand binding")?;
                let output = output.clone();
                Ok(OutputPlan {
                    rgb: vec![(
                        SAVE_WLED.into(),
                        local.devices[SAVE_WLED].endpoint_keys(),
                        Arc::new(move |_| {
                            if output.load(Ordering::Acquire) {
                                return Err(SAVE_WLED_OFFLINE.into());
                            }
                            Ok(Box::new(SaveWled(output.clone())))
                        }),
                    )],
                    ..Default::default()
                })
            }),
        });
        app.open_connections()?;
        for local in [&return_local, &replacement_local] {
            app.connections.workspace.as_mut().unwrap().local = local.clone();
            app.connections_command(APPLY_OUTPUTS, BN_CLICKED as u16)?;
            wait_for_wled(app, Phase::Ready)?;
            if !app
                .connections
                .verified
                .as_ref()
                .is_some_and(|(doc, bound)| doc == &candidate && bound == local)
            {
                return Err("Applied WLED binding was not verified".into());
            }
        }

        return_offline.store(true, Ordering::Release);
        app.connections_command(REVERT_OUTPUTS, BN_CLICKED as u16)?;
        wait_for_wled(app, Phase::Failed)?;
        if app.connections.previous.is_some()
            || app.native_lighting.as_ref() != Some(&return_local)
            || snapshot()?[..2] != before_return[..2]
        {
            return Err("WLED Return did not restore the earlier binding in memory".into());
        }
        app.save_installed_profile(&path, None)?;
        let document = Document::load(&path)?;
        if document != candidate
            || Local::read(&bindings, &document)? != return_local
            || crate::app::first_run::recovery_is_pending(&app.state_dir)
        {
            return Err("Ordinary Save did not persist the returned WLED binding".into());
        }

        replacement_offline.store(true, Ordering::Release);
        app.open_connections()?;
        app.connections.workspace.as_mut().unwrap().local = replacement_local.clone();
        app.connections_command(APPLY_OUTPUTS, BN_CLICKED as u16)?;
        wait_for_wled(app, Phase::Failed)?;
        app.save_installed_profile(&path, None)?;
        let document = Document::load(&path)?;
        if document != candidate
            || Local::read(&bindings, &document)? != replacement_local
            || crate::app::first_run::recovery_is_pending(&app.state_dir)
        {
            return Err("Ordinary Save did not persist the reapplied WLED binding".into());
        }
        Ok(())
    })();
    app.runtime = old_client;
    app.state_dir = old_state;
    app.installed_profile_root = old_root;
    app.saved_pair = old_saved;
    app.native_lighting = old_local;
    app.stopped_lighting = old_stopped;
    app.path = old_path;
    app.page = old_page;
    app.connections = old_editor;
    app.dirty = old_dirty;
    app.status = old_status;
    for (id, text) in old_captions {
        app.set_text(id, &text);
    }
    if result.is_ok() && old_page == Page::Connections {
        app.open_connections()?;
    }
    app.show_page();
    result
}

pub(super) fn snapshot_scan(state: &State) -> Result<(), String> {
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        if !a.connections.scannable() {
            return Ok(());
        }
        a.connections_command(SCAN, BN_CLICKED as u16)?;
    }
    settle(state)
}
pub(super) fn exercise(_hwnd: HWND, state: &State) -> Result<(), String> {
    let root = directory(state)?;
    let file = root.join("local.json");
    let (original, page, old_editor, original_dirty) = {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        if a.native_lighting.is_some() {
            return Err("Connections stand forbids native lighting".into());
        }
        let original = a.runtime.document().clone();
        let page = a.page;
        let original_dirty = a.dirty;
        a.dirty = false;
        let old = std::mem::replace(
            &mut a.connections,
            Editor::new(file.clone(), Some(stand_factory())).activation(true, true),
        );
        let mut doc = original.clone();
        doc.lighting.setup.devices = vec![crate::devices::Device {
            id: "connection-stand".into(),
            label: "Контроллер стенда".into(),
            role: crate::devices::Role::Canvas,
            driver: crate::devices::Driver::Fusion2 { headers: [27, 27] },
            leds: 54,
            rate_hz: 20,
            enabled: true,
        }];
        doc.lighting.setup.canvas = crate::devices::Canvas {
            width: 54,
            height: 1,
            points: (0..54)
                .map(|led| crate::devices::Point {
                    device: "connection-stand".into(),
                    led,
                    x: led as u32,
                    y: 0,
                })
                .collect(),
        };
        doc.lighting.groups = Groups {
            pc: vec!["connection-stand".into()],
            door: vec![],
        };
        doc.ambient = Default::default();
        doc.lcd.clear();
        doc.temperatures = Default::default();
        a.runtime
            .request_document_at(doc, root.join("runtime.json"))?;
        (original, page, old, original_dirty)
    };
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        a.page = Page::Connections;
        a.reset_editor(0);
        a.layout(a.width, a.height);
        a.open_connections()?;
    }
    snapshot_scan(state)?;
    let before = {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        if a.connections
            .inventory
            .as_ref()
            .is_none_or(|i| i.candidates.len() != 1)
        {
            return Err(format!("Connections stand metadata missing: {}", a.status));
        }
        unsafe {
            SendMessageW(a.h(LIST), LB_SETCURSEL, 0, 0);
        }
        a.connections_command(LIST, LBN_SELCHANGE as u16)?;
        if a.guard_connections_exit().is_ok() {
            return Err("Unsaved binding was not guarded".into());
        }
        a.connections_command(SAVE_BINDING, BN_CLICKED as u16)?;
        if !file.exists() || a.connections.dirty() {
            return Err("Binding UI did not save and clear dirty state".into());
        }
        if crate::app::lighting_outputs::Local::read(&file, a.runtime.document())?
            .devices
            .get("connection-stand")
            != Some(&crate::devices::Binding::Hid {
                path: r"\\?\hid#vid_048d&pid_5702#stand#{4d1e55b2-f16f-11cf-88cb-001111000030}"
                    .into(),
            })
        {
            return Err("Binding UI saved a different physical target".into());
        }
        std::fs::read(&file).map_err(|e| e.to_string())?
    };
    let original_revision = state
        .app
        .borrow()
        .as_ref()
        .unwrap()
        .runtime
        .output_revision();
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        a.connections_command(APPLY_OUTPUTS, BN_CLICKED as u16)?;
    }
    settle(state)?;
    let accepted_factory = {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        if a.runtime.output_revision() != original_revision + 1
            || a.runtime.outputs_ready() != Ok(true)
            || a.native_lighting.is_some()
            || a.dirty
        {
            return Err(
                "Connections GUI did not apply injected software outputs independently".into(),
            );
        }
        a.runtime.output_plan().rgb.remove(0).2
    };
    // Exercise retry/cancel controls on a real failed replacement of our own journal.
    {
        use std::os::windows::fs::OpenOptionsExt;
        let blocker = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(root.join("runtime.json"))
            .map_err(|e| e.to_string())?;
        let revision = state
            .app
            .borrow()
            .as_ref()
            .unwrap()
            .runtime
            .output_revision();
        {
            let mut slot = state.app.borrow_mut();
            let a = slot.as_mut().unwrap();
            a.connections_command(APPLY_OUTPUTS, BN_CLICKED as u16)?;
        }
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let failed = {
                let mut slot = state.app.borrow_mut();
                let a = slot.as_mut().unwrap();
                let _ = a.tick();
                a.runtime.configuration_error().is_some()
            };
            if failed {
                break;
            }
            if Instant::now() >= end {
                return Err("GUI failed journal did not reach retry/cancel state".into());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        {
            let mut slot = state.app.borrow_mut();
            let a = slot.as_mut().unwrap();
            let _ = a.tick();
            let current_revision = a.runtime.output_revision();
            if current_revision != revision {
                return Err(format!(
                    "GUI journal failure changed the output revision from {revision} to {current_revision}"
                ));
            }
            if unsafe { IsWindowEnabled(a.h(APPLY_OUTPUTS)) } == 0 {
                return Err("GUI journal failure disabled the retry action".into());
            }
            let expected = a.language.text("Повторить", "Retry");
            let label = a.text(APPLY_OUTPUTS);
            if label != expected {
                return Err(format!(
                    "GUI journal failure displayed {label:?} instead of {expected:?}"
                ));
            }
            a.connections_command(RESET_BINDING, BN_CLICKED as u16)?;
        }
        drop(blocker);
        settle(state)?;
        if state
            .app
            .borrow()
            .as_ref()
            .unwrap()
            .runtime
            .output_revision()
            != revision
        {
            return Err("GUI cancellation committed the failed proposal".into());
        }
    }
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        // Each Apply commits a fresh plan whose worker fails to open.
        a.connections.activation = Some(Activation {
            native: false,
            factory: std::sync::Arc::new(|_, doc, root| {
                let mut plan = super::super::super::stand::prepare(
                    doc,
                    root,
                    &super::super::super::stand::Feed::default(),
                )?;
                plan.rgb[0].2 =
                    std::sync::Arc::new(|_| Err("Injected GUI output open failure".into()));
                Ok(plan)
            }),
        });
    }
    for attempt in 1..=2 {
        {
            let mut slot = state.app.borrow_mut();
            let a = slot.as_mut().unwrap();
            a.connections_command(APPLY_OUTPUTS, BN_CLICKED as u16)?;
        }
        settle(state)?;
        let slot = state.app.borrow();
        let a = slot.as_ref().unwrap();
        if a.runtime.outputs_ready().is_ok() || !a.status.contains("Сбой подключения")
        {
            return Err(format!(
                "GUI concealed the injected open failure on attempt {attempt}"
            ));
        }
    }
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        a.connections_command(REVERT_OUTPUTS, BN_CLICKED as u16)?;
    }
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        if a.runtime.outputs_ready() != Ok(true)
            || !Arc::ptr_eq(&a.runtime.output_plan().rgb[0].2, &accepted_factory)
            || a.connections.previous.is_some()
            || std::fs::read(&file).map_err(|e| e.to_string())? != before
        {
            return Err(
                "GUI reversion did not restore outputs or changed the saved binding".into(),
            );
        }
        a.connections.activation = Some(Activation {
            native: false,
            factory: std::sync::Arc::new(|_, doc, root| {
                super::super::super::stand::prepare(
                    doc,
                    root,
                    &super::super::super::stand::Feed::default(),
                )
            }),
        });
        a.set_text(ENDPOINT, "invalid HID path");
        a.connections_command(ENDPOINT, EN_CHANGE as u16)?;
        if a.connections_command(SAVE_BINDING, BN_CLICKED as u16)
            .is_ok()
            || std::fs::read(&file).map_err(|e| e.to_string())? != before
        {
            return Err("Invalid UI binding changed saved data".into());
        }
        a.connections_command(RESET_BINDING, BN_CLICKED as u16)?;
        let mut external = before.clone();
        external.push(b' ');
        std::fs::write(&file, &external).map_err(|e| e.to_string())?;
        a.set_text(
            ENDPOINT,
            r"\\?\hid#vid_048d&pid_5702#alternate#{4d1e55b2-f16f-11cf-88cb-001111000030}",
        );
        a.connections_command(ENDPOINT, EN_CHANGE as u16)?;
        if a.connections_command(SAVE_BINDING, BN_CLICKED as u16)
            .is_ok()
            || std::fs::read(&file).map_err(|e| e.to_string())? != external
        {
            return Err("UI overwrote an external binding edit".into());
        }
        a.connections_command(RESET_BINDING, BN_CLICKED as u16)?;
        a.connections_command(REMOVE, BN_CLICKED as u16)?;
        a.connections_command(SAVE_BINDING, BN_CLICKED as u16)?;
        if !a.text(ENDPOINT).is_empty()
            || !crate::app::lighting_outputs::Local::read_draft(&file, a.runtime.document())?
                .devices
                .is_empty()
        {
            return Err("Removed binding remained in the UI or file".into());
        }
        let revision = a.runtime.output_revision();
        if a.connections_command(APPLY_OUTPUTS, BN_CLICKED as u16)
            .is_ok()
            || a.runtime.output_revision() != revision
            || a.runtime.pending_configuration()
            || a.runtime.outputs_ready() != Ok(true)
        {
            return Err("Incomplete binding apply changed active outputs".into());
        }
        a.connections.scan.cancel();
        let journal = journal_path(&a.state_dir, a.path.as_deref(), &original);
        a.runtime.request_document_at(original.clone(), journal)?;
    }
    settle(state)?;
    {
        let mut slot = state.app.borrow_mut();
        let a = slot.as_mut().unwrap();
        if a.dirty {
            return Err("Private binding edits marked the portable profile dirty".into());
        }
        a.dirty = original_dirty;
        a.connections = old_editor;
        a.page = page;
        a.reset_editor(0);
        a.layout(a.width, a.height);
        if page == Page::Connections {
            a.open_connections()?;
        }
        a.show_page();
        if a.runtime.document() != &original {
            return Err("Connections stand changed the portable document".into());
        }
        exercise_installed_save(a, &root)?;
    }
    eprintln!(
        "Connections stand PASS: metadata selection, save, apply, journal failure/cancel, repeated open failures, restoration of the accepted output, invalid input, external edit, removal and installed WLED Save consent and Return; only software providers"
    );
    Ok(())
}
