//! Opt-in native WebView2 test. The offscreen editor has only software outputs.
use super::*;
use crate::{
    devices::{Canvas, Device, Driver, Point, Role},
    runtime::output::Snapshot,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::{thread, time::Duration};
use webview2_com::{
    ExecuteScriptCompletedHandler,
    Microsoft::Web::WebView2::Win32::{ICoreWebView2, ICoreWebView2_2, ICoreWebView2Environment7},
    take_pwstr,
};
use windows::core::{HSTRING, Interface, PWSTR};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};

const RGB: &str = "webview-fixture";
const FAILED_LCD: &str = "retry-lcd";
const OTHER_LCD: &str = "neighbor-lcd";

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static LCD_RETRY: RefCell<Option<Arc<LcdRetryFixture>>> = const { RefCell::new(None) };
    static PROFILE_IMPORT: Cell<bool> = const { Cell::new(false) };
    static PROFILE_IMPORT_PATH: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct LcdRetryFixture {
    opens: AtomicUsize,
    released: AtomicUsize,
}

pub(super) fn lcd_retry_enabled() -> bool {
    LCD_RETRY.with(|slot| slot.borrow().is_some())
}

pub(super) fn attach_retry_lcd(
    runtime: &mut Runtime,
    assets: &Path,
    feed: &crate::ui::stand::Feed,
) -> Result<(), String> {
    let Some(fixture) = LCD_RETRY.with(|slot| slot.borrow().clone()) else {
        return Ok(());
    };
    let plan = crate::ui::stand::prepare(runtime.document(), assets, feed)?;
    let (id, keys, factory) = plan
        .lcd
        .into_iter()
        .find(|(id, _, _)| id == FAILED_LCD)
        .ok_or("Missing fixture LCD")?;
    runtime.attach_lcd(
        &id,
        keys,
        Arc::new(move |config, cancel| {
            let open = fixture.opens.fetch_add(1, Ordering::SeqCst) + 1;
            if open <= 4 {
                return Err("LCD fixture unavailable".into());
            }
            let deadline = Instant::now() + Duration::from_secs(8);
            while fixture.released.load(Ordering::SeqCst) < open {
                if cancel.cancelled() || Instant::now() >= deadline {
                    return Err("LCD fixture was not released".into());
                }
                thread::sleep(Duration::from_millis(10));
            }
            if open == 5 {
                return Err("LCD fixture first manual failure".into());
            }
            factory(config, cancel)
        }),
    )?;
    runtime.enable_registered_output_recovery();
    Ok(())
}

#[test]
#[ignore = "requires an interactive Windows desktop and a local WebView2 runtime"]
fn selected_lcd_retry_posts_one_command_and_preserves_neighbors() {
    let root = std::env::temp_dir().join(format!(
        "prismestra-lcd-retry-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let state_dir = root.join("state");
    let asset_dir = state_dir.join("assets");
    std::fs::create_dir_all(&asset_dir).unwrap();
    let media = crate::app::assets::Store::new(asset_dir)
        .unwrap()
        .put(
            include_bytes!("../../lcd/fixtures/two-frame.apng"),
            crate::lcd::media::MAX_SOURCE,
        )
        .unwrap();
    let mut document = Document::from_lighting(project(&Options::default()).unwrap().0).unwrap();
    for (id, label) in [(FAILED_LCD, "Selected LCD"), (OTHER_LCD, "Neighbor LCD")] {
        document.lighting.setup.devices.push(Device {
            id: id.into(),
            label: label.into(),
            role: Role::Lcd,
            driver: Driver::TtLcd,
            leds: 0,
            rate_hz: 25,
            enabled: true,
        });
        document.lighting.groups.pc.push(id.into());
        document.lcd.push(crate::app::document::Lcd {
            device: id.into(),
            config: crate::app::lcd::Config {
                enabled: true,
                media: Some(media.clone()),
                ..Default::default()
            },
        });
    }
    document.lighting.setup.devices.push(Device {
        id: RGB.into(),
        label: "Neighbor RGB".into(),
        role: Role::Canvas,
        driver: Driver::OpenRgb,
        leds: 1,
        rate_hz: 25,
        enabled: true,
    });
    document.lighting.groups.pc.push(RGB.into());
    document.lighting.setup.canvas.points.push(Point {
        device: RGB.into(),
        led: 0,
        x: 0,
        y: 0,
    });
    let profile = root.join("profile.json");
    document.save(&profile).unwrap();
    ENABLED.set(true);
    LCD_RETRY.with(|slot| slot.replace(Some(Arc::new(LcdRetryFixture::default()))));
    let result = run_inner(
        vec![
            "--selftest".into(),
            "--no-snapshot".into(),
            "--project".into(),
            profile.into_os_string(),
            "--state-dir".into(),
            state_dir.into_os_string(),
        ],
        None,
    );
    LCD_RETRY.with(|slot| slot.replace(None));
    ENABLED.set(false);
    result.unwrap();
}

pub(super) fn enabled() -> bool {
    ENABLED.get()
}

pub(super) fn profile_import_enabled() -> bool {
    PROFILE_IMPORT.get()
}

pub(super) fn take_profile_import_path() -> Option<PathBuf> {
    PROFILE_IMPORT_PATH.with(|path| path.borrow_mut().take())
}

#[test]
#[ignore = "requires an interactive Windows desktop and a local WebView2 runtime"]
fn profile_import_keeps_rgb_live_until_explicit_apply_in_both_editors() {
    let root = std::env::temp_dir().join(format!(
        "prismestra-profile-import-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let profile = root.join("incumbent.json");
    let mut document = Document::from_lighting(project(&Options::default()).unwrap().0).unwrap();
    document.lighting.setup.devices.push(Device {
        id: RGB.into(),
        label: "Import fixture RGB".into(),
        role: Role::Canvas,
        driver: Driver::OpenRgb,
        leds: 1,
        rate_hz: 25,
        enabled: true,
    });
    document.lighting.groups.pc.push(RGB.into());
    document.lighting.setup.canvas.points.push(Point {
        device: RGB.into(),
        led: 0,
        x: 0,
        y: 0,
    });
    document.save(&profile).unwrap();
    ENABLED.set(true);
    PROFILE_IMPORT.set(true);
    let result = run_inner(
        vec![
            "--selftest".into(),
            "--no-snapshot".into(),
            "--project".into(),
            profile.into_os_string(),
            "--state-dir".into(),
            root.join("state").into_os_string(),
        ],
        None,
    );
    let _ = take_profile_import_path();
    PROFILE_IMPORT.set(false);
    ENABLED.set(false);
    result.unwrap();
    if let Err(error) = std::fs::remove_dir_all(root) {
        eprintln!("Could not remove the isolated import fixture: {error}");
    }
}

#[test]
#[ignore = "requires an interactive Windows desktop and a local WebView2 runtime"]
fn browser_process_crash_preserves_resident_rgb_and_committed_draft() {
    let root = std::env::temp_dir().join(format!(
        "prismestra-webview-crash-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let setup = root.join("setup.json");
    Setup {
        version: 1,
        devices: vec![Device {
            id: RGB.into(),
            label: "Software RGB".into(),
            role: Role::Canvas,
            driver: Driver::OpenRgb,
            leds: 1,
            rate_hz: 25,
            enabled: true,
        }],
        canvas: Canvas {
            width: 1,
            height: 1,
            points: vec![Point {
                device: RGB.into(),
                led: 0,
                x: 0,
                y: 0,
            }],
        },
    }
    .save(&setup)
    .unwrap();
    ENABLED.set(true);
    let result = run_inner(
        vec![
            "--selftest".into(),
            "--no-snapshot".into(),
            "--state-dir".into(),
            root.join("state").into_os_string(),
            "--setup".into(),
            setup.into_os_string(),
        ],
        None,
    );
    ENABLED.set(false);
    result.unwrap();
}

fn core(state: &State) -> Option<ICoreWebView2> {
    state
        .webview
        .borrow()
        .as_ref()
        .map(web_shell::WebShell::test_core)
}

fn browser_pid(core: &ICoreWebView2) -> Option<u32> {
    let mut pid = 0;
    unsafe { core.BrowserProcessId(&mut pid) }.ok()?;
    (pid != 0).then_some(pid)
}

fn stop_test_browser(core: &ICoreWebView2, expected_folder: &Path) -> Result<u32, String> {
    let environment = unsafe {
        core.cast::<ICoreWebView2_2>()
            .and_then(|core| core.Environment())
            .and_then(|env| env.cast::<ICoreWebView2Environment7>())
    }
    .map_err(|error| error.to_string())?;
    let mut folder = PWSTR::null();
    unsafe { environment.UserDataFolder(&mut folder) }.map_err(|error| error.to_string())?;
    let folder = std::fs::canonicalize(take_pwstr(folder)).map_err(|error| error.to_string())?;
    if folder != std::fs::canonicalize(expected_folder).map_err(|error| error.to_string())? {
        return Err("WebView2 is not using the isolated fixture folder".into());
    }

    let pid = browser_pid(core).ok_or("No WebView2 browser PID")?;
    let browser = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE,
            0,
            pid,
        )
    };
    if browser.is_null() {
        return Err(last("Open isolated WebView2 browser process"));
    }
    let result = (|| {
        let mut image = vec![0u16; 32768];
        let mut len = image.len() as u32;
        if unsafe { QueryFullProcessImageNameW(browser, 0, image.as_mut_ptr(), &mut len) } == 0 {
            return Err(last("Identify isolated WebView2 browser process"));
        }
        let image = String::from_utf16_lossy(&image[..len as usize]);
        let expected_image = Path::new(&image)
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("msedgewebview2.exe"));
        if !expected_image || browser_pid(core) != Some(pid) {
            return Err("The isolated WebView2 browser process changed".into());
        }
        if unsafe { TerminateProcess(browser, 1) } == 0 {
            return Err(last("Terminate isolated WebView2 browser process"));
        }
        if unsafe { WaitForSingleObject(browser, 5000) } != WAIT_OBJECT_0 {
            return Err("Isolated WebView2 browser did not exit".into());
        }
        Ok(pid)
    })();
    unsafe { CloseHandle(browser) };
    result
}

fn eval(core: &ICoreWebView2, script: &str) -> Result<String, String> {
    let core = core.clone();
    let script = HSTRING::from(script);
    let value = Rc::new(RefCell::new(String::new()));
    let result = Rc::clone(&value);
    ExecuteScriptCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| {
            unsafe { core.ExecuteScript(&script, &handler) }.map_err(Into::into)
        }),
        Box::new(move |status, text| {
            status?;
            result.replace(text);
            Ok(())
        }),
    )
    .map_err(|error| error.to_string())?;
    Ok(value.take())
}

fn rgb(state: &State) -> Option<(usize, Snapshot, Scene)> {
    let slot = state.app.borrow();
    runtime_rgb(&slot.as_ref()?.runtime)
}

fn runtime_rgb(client: &Client) -> Option<(usize, Snapshot, Scene)> {
    client.read(|runtime| {
        Some((
            std::ptr::from_ref(runtime) as usize,
            runtime.host().status(RGB)?,
            runtime.project().scene.clone(),
        ))
    })
}

fn wait(state: &State, label: &str, mut ready: impl FnMut() -> bool) -> Result<(), String> {
    wait_until(state, label, Duration::from_secs(12), &mut ready)
}

fn wait_until(
    state: &State,
    label: &str,
    duration: Duration,
    mut ready: impl FnMut() -> bool,
) -> Result<(), String> {
    let deadline = Instant::now() + duration;
    loop {
        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if lcd_retry_enabled() || profile_import_enabled() {
            state
                .app
                .borrow_mut()
                .as_mut()
                .ok_or("Fixture editor closed")?
                .tick()?;
        }
        modern::maintain(state);
        modern::recover_failed_browser(state);
        if ready() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!("Timed out waiting for {label}"));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

pub(super) fn exercise_profile_import(state: &State) -> Result<(), String> {
    let (original, source, state_dir) = {
        let slot = state.app.borrow();
        let app = slot.as_ref().ok_or("No import fixture editor")?;
        (
            app.runtime.document().clone(),
            app.path.clone().ok_or("No import fixture source")?,
            app.state_dir.clone(),
        )
    };
    let source_bytes = std::fs::read(&source).map_err(|error| error.to_string())?;
    let local = crate::app::lighting_outputs::Local {
        version: 1,
        devices: [(
            RGB.to_owned(),
            crate::devices::Binding::OpenRgb {
                endpoint: "127.0.0.1:6742".parse().unwrap(),
                identity: "a".repeat(64),
                topology: "b".repeat(64),
            },
        )]
        .into(),
        monitors: Default::default(),
        door_brightness: 60,
    };
    local.validate(&original)?;
    let bindings = state_dir.join("lighting-local.json");
    let binding_bytes = serde_json::to_vec(&local).map_err(|error| error.to_string())?;
    std::fs::write(&bindings, &binding_bytes).map_err(|error| error.to_string())?;
    let draft_path = state_dir.join("import-connections-draft.json");
    let mut draft = local.clone();
    draft.devices.insert(
        "old-profile-only".into(),
        crate::devices::Binding::OpenRgb {
            endpoint: "127.0.0.1:6742".parse().unwrap(),
            identity: "c".repeat(64),
            topology: "d".repeat(64),
        },
    );
    std::fs::write(&draft_path, serde_json::to_vec(&draft).unwrap())
        .map_err(|error| error.to_string())?;
    {
        let mut slot = state.app.borrow_mut();
        slot.as_mut().unwrap().connections =
            connections::Editor::new(draft_path.clone(), None).activation(true, true);
    }
    let assets = crate::app::assets::Store::new(state_dir.join("assets"))?;
    let hwnd = state.editor_window.get();
    let active_rgb = || {
        let slot = state.app.borrow();
        runtime_rgb(slot.as_ref()?.output_runtime())
    };
    let saved_files_intact = || {
        assert_eq!(std::fs::read(&source).unwrap(), source_bytes);
        assert_eq!(std::fs::read(&bindings).unwrap(), binding_bytes);
    };
    wait(state, "incumbent RGB software writes", || {
        active_rgb().is_some_and(|(_, status, _)| status.submitted >= 3)
    })?;

    let mut view = None;
    for (shell, extension, brightness) in [
        ("Win32", "json", 31),
        ("Win32", "zip", 42),
        ("WebView2", "json", 53),
        ("WebView2", "zip", 64),
    ] {
        let case = format!("{shell}/{extension}");
        let mut imported = original.clone();
        imported.lighting.scene.brightness = brightness;
        let path = state_dir.join(format!("import-{shell}.{extension}"));
        if extension == "zip" {
            crate::app::bundle::export(&path, &imported, &assets)?;
        } else {
            imported.save(&path)?;
        }
        let revision = {
            let mut slot = state.app.borrow_mut();
            let app = slot.as_mut().unwrap();
            // Treat the running software sink as bound for the import
            // handoff. Selftest still supplies only software factories.
            app.native_lighting = Some(local.clone());
            app.dirty = false;
            app.output_runtime().output_revision()
        };
        if shell == "WebView2" && view.is_none() {
            modern::open(state)?;
            view = Some(core(state).ok_or("No import fixture WebView2 controller")?);
        }
        let diagnostics = |error| {
            let slot = state.app.borrow();
            let app = slot.as_ref().unwrap();
            let active = app.output_runtime();
            format!(
                "{error}; case={case}; status={:?}; path={:?}; editor brightness={}; output revision={}; active RGB={:?}",
                app.status,
                app.path,
                app.runtime.project().scene.brightness,
                active.output_revision(),
                runtime_rgb(active).map(|(_, rgb, scene)| (rgb, scene.brightness))
            )
        };
        let before = active_rgb().ok_or("Missing incumbent RGB")?;
        PROFILE_IMPORT_PATH.with(|slot| slot.replace(Some(path.clone())));
        if let Some(view) = &view {
            wait(state, &format!("{case} WebView2 Settings enabled"), || {
                eval(
                    view,
                    "!!state&&!state.pending&&!busy()&&!!document.querySelector('nav [data-view=settings]')",
                )
                .as_deref()
                    == Ok("true")
            })
            .map_err(diagnostics)?;
            click_import_control(view, "nav [data-view=settings]")?;
            wait(state, &format!("{case} WebView2 Open enabled"), || {
                eval(
                    view,
                    "!!state&&!state.pending&&!busy()&&!!document.querySelector('#profile-settings [data-action=open]:enabled')",
                )
                .as_deref()
                    == Ok("true")
            })
            .map_err(diagnostics)?;
            click_import_control(view, "#profile-settings [data-action=open]")?;
        } else {
            unsafe { SendMessageW(hwnd, WM_COMMAND, OPEN as usize, 0) };
        }
        wait(state, &format!("{case} editor preview"), || {
            let slot = state.app.borrow();
            let app = slot.as_ref().unwrap();
            app.path.as_deref() == Some(&path)
                && app.runtime.document() == &imported
                && app.native_lighting.is_none()
                && app.pending_open.is_none()
        })
        .map_err(diagnostics)?;
        assert!(take_profile_import_path().is_none(), "{case} bypassed OPEN");
        let preview = active_rgb().ok_or("Incumbent RGB disappeared after Open")?;
        wait(state, &format!("{case} writes after Open"), || {
            active_rgb().is_some_and(|(_, status, _)| status.submitted > preview.1.submitted)
        })
        .map_err(diagnostics)?;
        let during = active_rgb().ok_or("Incumbent RGB disappeared during preview")?;
        assert_same_rgb(&before, &during);
        assert_eq!(
            state
                .app
                .borrow()
                .as_ref()
                .unwrap()
                .output_runtime()
                .output_revision(),
            revision
        );
        saved_files_intact();

        if let Some(view) = &view {
            wait(state, &format!("{case} WebView2 preview snapshot"), || {
                eval(
                    view,
                    &format!(
                        "state?.scene.brightness==={brightness}&&!state.native&&!state.pending"
                    ),
                )
                .as_deref()
                    == Ok("true")
            })
            .map_err(diagnostics)?;
            click_import_control(view, "nav [data-view=settings]")?;
            wait(state, &format!("{case} Settings"), || {
                eval(
                    view,
                    "!!document.querySelector('#main [data-view=connections]')",
                )
                .as_deref()
                    == Ok("true")
            })
            .map_err(diagnostics)?;
            click_import_control(view, "#main [data-view=connections]")?;
            wait(state, &format!("{case} Connections Apply enabled"), || {
                eval(
                    view,
                    "state?.nativeForm?.page==='connections'&&!!document.querySelector('#footer-apply:enabled')",
                )
                .as_deref()
                    == Ok("true")
            })
            .map_err(diagnostics)?;
            click_import_control(view, "#footer-apply")?;
        } else {
            unsafe { SendMessageW(hwnd, WM_COMMAND, NAV_CONNECTIONS as usize, 0) };
            if extension == "json" {
                let before_save =
                    active_rgb().ok_or("Missing incumbent RGB before Save binding")?;
                {
                    let mut slot = state.app.borrow_mut();
                    let app = slot.as_mut().unwrap();
                    app.select_connection_device(RGB)?;
                    native_forms::apply_text_fields(
                        app,
                        &[(connections::ENDPOINT, "127.0.0.1:6743".into())],
                    )?;
                    app.connections_command(connections::SAVE_BINDING, BN_CLICKED as u16)?;
                    assert!(!app.connection_switching());
                    assert_eq!(app.output_runtime().output_revision(), revision);
                }
                let read = crate::app::lighting_outputs::Local::read_draft(&draft_path, &imported)?;
                assert_eq!(
                    read.devices.get("old-profile-only"),
                    draft.devices.get("old-profile-only")
                );
                assert!(matches!(
                    read.devices.get(RGB),
                    Some(crate::devices::Binding::OpenRgb { endpoint, .. }) if endpoint.port() == 6743
                ));
                wait(state, "incumbent RGB continued after Save binding", || {
                    active_rgb()
                        .is_some_and(|(_, status, _)| status.submitted > before_save.1.submitted)
                })
                .map_err(diagnostics)?;
                let still_active =
                    active_rgb().ok_or("Incumbent RGB disappeared after Save binding")?;
                assert_same_rgb(&before, &still_active);
                saved_files_intact();
                println!(
                    "Profile import {case} Save binding PASS: incumbent generation {} continued through {} submissions",
                    still_active.1.generation, still_active.1.submitted
                );
            }
            let mut slot = state.app.borrow_mut();
            let app = slot.as_mut().unwrap();
            app.connections_command(connections::APPLY_OUTPUTS, BN_CLICKED as u16)
                .map_err(|error| format!("{case} explicit Apply failed: {error}"))?;
        }
        wait(
            state,
            &format!("{case} committed Apply and RGB write"),
            || {
                let slot = state.app.borrow();
                let app = slot.as_ref().unwrap();
                let active = app.output_runtime();
                active.output_revision() == revision + 1
                    && active.document() == &imported
                    && std::ptr::eq(active, &app.runtime)
                    && !app.connection_switching()
                    && runtime_rgb(active).is_some_and(|(_, rgb, scene)| {
                        rgb.submitted > 0 && scene.brightness == brightness
                    })
            },
        )
        .map_err(diagnostics)?;
        let committed = active_rgb().ok_or("Missing applied RGB")?;
        wait(
            state,
            &format!("{case} continued writes after Apply"),
            || active_rgb().is_some_and(|(_, status, _)| status.submitted > committed.1.submitted),
        )
        .map_err(diagnostics)?;
        let after = active_rgb().ok_or("Applied RGB stopped")?;
        assert_same_rgb(&committed, &after);
        assert_eq!(after.0, before.0, "{case} replaced the output runtime");
        saved_files_intact();
        let on_disk = crate::app::lighting_outputs::Local::read_draft(&draft_path, &imported)?;
        assert_eq!(
            on_disk.devices.get("old-profile-only"),
            draft.devices.get("old-profile-only")
        );
        println!(
            "Profile import {case} PASS: preview kept generation {} and RGB submissions {} -> {}; Apply revision {} -> {} with RGB submissions {} -> {}",
            before.1.generation,
            before.1.submitted,
            during.1.submitted,
            revision,
            revision + 1,
            committed.1.submitted,
            after.1.submitted
        );

        if shell == "Win32" && extension == "json" {
            unsafe { SendMessageW(hwnd, WM_COMMAND, connections::REVERT_OUTPUTS as usize, 0) };
            wait(state, "Win32 Return restored the prior profile", || {
                let slot = state.app.borrow();
                let app = slot.as_ref().unwrap();
                let active = app.output_runtime();
                app.path.as_deref() == Some(&source)
                    && app.native_lighting.as_ref() == Some(&local)
                    && active.document() == &original
                    && active.output_revision() == revision + 2
                    && std::ptr::eq(active, &app.runtime)
                    && !app.connection_switching()
                    && runtime_rgb(active).is_some_and(|(identity, rgb, scene)| {
                        identity == before.0 && rgb.submitted > 0 && scene == before.2
                    })
            })
            .map_err(diagnostics)?;
            let restored = active_rgb().ok_or("Missing RGB after Return")?;
            wait(state, "Win32 Return continued RGB writes", || {
                active_rgb().is_some_and(|(_, status, _)| status.submitted > restored.1.submitted)
            })
            .map_err(diagnostics)?;
            let resumed = active_rgb().ok_or("Restored RGB stopped")?;
            assert_same_rgb(&restored, &resumed);
            saved_files_intact();
            println!(
                "Profile import {case} Return PASS: restored the prior profile and local binding at revision {}, RGB submissions {} -> {}",
                revision + 2,
                restored.1.submitted,
                resumed.1.submitted
            );
        }
    }

    let mut at_stop = original;
    at_stop.lighting.scene.brightness = 75;
    let stop_path = state_dir.join("import-before-tray-stop.json");
    at_stop.save(&stop_path)?;
    let revision = {
        let mut slot = state.app.borrow_mut();
        let app = slot.as_mut().unwrap();
        app.native_lighting = Some(local.clone());
        app.dirty = false;
        app.output_runtime().output_revision()
    };
    PROFILE_IMPORT_PATH.with(|slot| slot.replace(Some(stop_path.clone())));
    unsafe { SendMessageW(hwnd, WM_COMMAND, OPEN as usize, 0) };
    wait(state, "import preview before Tray Stop", || {
        let slot = state.app.borrow();
        let app = slot.as_ref().unwrap();
        app.path.as_deref() == Some(&stop_path)
            && app.runtime.document() == &at_stop
            && app
                .preview_owner
                .as_ref()
                .is_some_and(|owner| owner.local.as_ref() == Some(&local))
    })?;
    unsafe { SendMessageW(hwnd, WM_COMMAND, connections::APPLY_OUTPUTS as usize, 0) };
    {
        // Let only the output runtime observe the commit. The next App event
        // must be Stop, before its normal connection-switch reconciliation.
        let deadline = Instant::now() + Duration::from_secs(12);
        let mut slot = state.app.borrow_mut();
        let app = slot.as_mut().unwrap();
        assert!(
            app.connection_switching(),
            "Apply was not queued before Stop"
        );
        let output = app.output_runtime_mut();
        loop {
            output.tick(crate::clock::monotonic_us(), wall())?;
            if output.output_revision() == revision + 1 {
                assert_eq!(output.document(), &at_stop);
                break;
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "Apply did not commit before Stop: {:?}",
                    output.configuration_error()
                ));
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(app.preview_owner.is_some() && app.connection_switching());
    }
    let stop_epoch = state.final_stop_render.get().epoch;
    resident::request(state, resident::Action::Stop, false)?;
    assert_eq!(state.session_action.get(), resident::Action::Stop);
    let _shell = resident::Shell::create(state, false)?;
    wait(
        state,
        "Tray Stop finished after the unobserved Apply",
        || {
            state.session_action.get() == resident::Action::None
                && state.final_stop_render.get().epoch != stop_epoch
        },
    )?;
    let slot = state.app.borrow();
    let app = slot.as_ref().unwrap();
    assert_eq!(app.path.as_deref(), Some(stop_path.as_path()));
    assert_eq!(app.output_runtime().document(), &at_stop);
    assert!(app.preview_owner.is_none());
    assert!(app.native_lighting.is_none() && app.stopped_lighting.is_none());
    assert!(!app.connection_switching());
    saved_files_intact();
    println!(
        "Profile import Tray Stop PASS: retained committed document and path with no old local binding"
    );
    Ok(())
}

fn click_import_control(view: &ICoreWebView2, selector: &str) -> Result<(), String> {
    let result = eval(
        view,
        &format!(
            "(()=>{{const button=document.querySelector({});if(!button||button.disabled)return false;button.click();return true}})()",
            serde_json::json!(selector),
        ),
    )?;
    if result == "true" {
        Ok(())
    } else {
        Err(format!(
            "WebView2 import control unavailable: {selector} ({result})"
        ))
    }
}

pub(super) fn exercise_lcd_retry(state: &State) -> Result<(), String> {
    let fixture = LCD_RETRY
        .with(|slot| slot.borrow().clone())
        .ok_or("Missing LCD fixture")?;
    // The test already attached memory-only RGB and LCD factories; this marker
    // enables connected-view IPC without installing or attaching real bindings.
    state.app.borrow_mut().as_mut().unwrap().native_lighting =
        Some(crate::app::lighting_outputs::Local {
            version: 1,
            devices: Default::default(),
            monitors: Default::default(),
            door_brightness: 60,
        });
    let status = |id| {
        state
            .app
            .borrow()
            .as_ref()
            .unwrap()
            .runtime
            .read(|runtime| runtime.lcd_status(id))
            .unwrap()
    };
    let document = state
        .app
        .borrow()
        .as_ref()
        .unwrap()
        .runtime
        .read(|runtime| runtime.document().clone());
    modern::open(state)?;
    let view = core(state).ok_or("No fixture WebView2 controller")?;
    let check = |script: &str| eval(&view, script).as_deref() == Ok("true");
    wait(state, "fixture snapshot", || {
        check("state?.devices.length===3")
    })?;
    eval(
        &view,
        "document.querySelector('nav [data-view=devices]').click()",
    )?;
    wait(state, "device list", || {
        check("state.editor?.page==='devices'")
    })?;
    eval(
        &view,
        "document.querySelector('[data-device-id=retry-lcd]').click()",
    )?;
    wait(state, "selected LCD properties", || {
        check("selectedRetryOutput()==='retry-lcd'")
    })?;
    wait_until(
        state,
        "LCD retry after automatic exhaustion",
        Duration::from_secs(32),
        || {
            check(
                "(()=>{const b=document.querySelector('[data-output-retry=retry-lcd]');return !!b&&!b.hidden&&b.getAttribute('aria-disabled')==='false'})()",
            )
        },
    )?;
    assert_eq!(fixture.opens.load(Ordering::SeqCst), 4);
    assert!(check(
        "document.querySelector('[data-output-retry=neighbor-lcd]').hidden && document.querySelector('[data-output-retry=webview-fixture]').hidden"
    ));
    let lcd_before = status(OTHER_LCD);
    let rgb_before = rgb(state).ok_or("Missing neighbor RGB")?;
    assert!(lcd_before.frames_sent > 0 && rgb_before.1.submitted > 0);

    let manual_failure = "LCD fixture first manual failure";
    let pending = serde_json::json!(state.language.text("Подключаемся…", "Connecting…"));
    let failed = serde_json::json!(state.language.text(manual_failure, "Connection failed"));
    let submitted = serde_json::json!(
        state
            .language
            .text("Отправлено на устройство", "Sent to device")
    );
    let retry_diagnostics = |error| {
        let web = eval(
            &view,
            "({language:uiLanguage,requests:retryRequest,retry:outputRetries.get('retry-lcd'),focus:document.activeElement?.id,feedback:document.querySelector('#device-status-retry-lcd-retry-status')?.textContent,outputStatus:document.querySelector('[data-output-status=retry-lcd]')?.textContent})",
        );
        format!(
            "{error}; factory opens={}; WebView={web:?}",
            fixture.opens.load(Ordering::SeqCst)
        )
    };
    let click = "(()=>{const b=document.querySelector('[data-output-retry=retry-lcd]');b.focus();b.click();b.click()})()";
    eval(&view, click)?;
    wait(state, "one manual attempt and pending feedback", || {
        fixture.opens.load(Ordering::SeqCst) == 5
            && check(&format!(
                "document.querySelector('#device-status-retry-lcd-retry-status').textContent==={pending} && retryRequest===1 && document.activeElement?.dataset.outputRetry==='retry-lcd'",
            ))
    })
    .map_err(retry_diagnostics)?;
    fixture.released.store(5, Ordering::SeqCst);
    wait(state, "failed retry feedback and new ticket", || {
        check(&format!(
            "document.querySelector('#device-status-retry-lcd-retry-status').textContent==={failed} && outputRetryTicket('retry-lcd')!==null && document.activeElement?.dataset.outputRetry==='retry-lcd'",
        ))
    })
    .map_err(retry_diagnostics)?;
    assert_eq!(status(FAILED_LCD).error.as_deref(), Some(manual_failure));
    eval(&view, click)?;
    wait(state, "second manual attempt", || {
        fixture.opens.load(Ordering::SeqCst) == 6
    })
    .map_err(retry_diagnostics)?;
    fixture.released.store(6, Ordering::SeqCst);
    wait(state, "submitted frame feedback and focus", || {
        check(&format!(
            "document.querySelector('#device-status-retry-lcd-retry-status').textContent==={submitted} && retryRequest===2 && document.activeElement?.dataset.outputRetry==='retry-lcd' && document.querySelector('[data-output-status=retry-lcd]').textContent==={submitted}",
        ))
    })
    .map_err(retry_diagnostics)?;
    assert!(status(FAILED_LCD).frames_sent > 0);
    let lcd_after = status(OTHER_LCD);
    assert_eq!(lcd_before.generation, lcd_after.generation);
    assert!(lcd_after.frames_sent > lcd_before.frames_sent);
    let rgb_after = rgb(state).unwrap();
    assert_same_rgb(&rgb_before, &rgb_after);
    assert_eq!(fixture.opens.load(Ordering::SeqCst), 6);
    assert_eq!(
        state
            .app
            .borrow()
            .as_ref()
            .unwrap()
            .runtime
            .read(|runtime| runtime.document().clone()),
        document
    );
    println!(
        "LCD retry WebView2 PASS. Four automatic opens, one per explicit request. Neighbor LCD generation {} frames {} -> {}, RGB generation {} submissions {} -> {}.",
        lcd_before.generation,
        lcd_before.frames_sent,
        lcd_after.frames_sent,
        rgb_before.1.generation,
        rgb_before.1.submitted,
        rgb_after.1.submitted
    );
    Ok(())
}

pub(super) fn exercise(state: &State) -> Result<(), String> {
    let editor = state.editor_window.get();
    let draft_path = state
        .app
        .borrow()
        .as_ref()
        .unwrap()
        .state_dir
        .join("editor-scene-draft.json");
    let draft_brightness = || {
        crate::ui::catalog::draft::Draft::load(&draft_path)
            .ok()
            .flatten()
            .map(|draft| draft.scene.brightness)
    };
    modern::open(state)?;
    let initial = core(state).ok_or("No initial WebView2 controller")?;
    wait(state, "initial WebView2 snapshot and RGB frames", || {
        eval(
            &initial,
            "typeof draft !== 'undefined' && draft?.brightness === 60",
        )
        .as_deref()
            == Ok("true")
            && rgb(state).is_some_and(|(_, output, _)| output.submitted >= 3)
    })?;
    let opened = eval(
        &initial,
        "openEntry(state.library.find(entry=>entry.id==='noise')); draft.brightness=37; editDraft(); flushPreview(); draftOrigin?.id==='noise'",
    )?;
    if opened != "true" {
        return Err("WebView did not open the seeded Soft light scene".into());
    }
    wait(state, "draft IPC write", || draft_brightness() == Some(37))?;
    let committed = std::fs::read(&draft_path).map_err(|error| error.to_string())?;
    let before = rgb(state).ok_or("Software RGB output disappeared")?;
    let old_pid = stop_test_browser(&initial, &draft_path.with_file_name("webview-editor"))?;
    drop(initial);
    thread::sleep(Duration::from_millis(250));
    let during = rgb(state).ok_or("Software RGB output lost the browser crash window")?;
    println!(
        "WebView2 browser {old_pid} exited, software submissions {} -> {}",
        before.1.submitted, during.1.submitted
    );
    assert_same_rgb(&before, &during);
    wait(
        state,
        "replacement WebView2 browser and restored draft",
        || {
            core(state).is_some_and(|replacement| {
                browser_pid(&replacement).is_some_and(|pid| pid != old_pid)
                    && eval(
                        &replacement,
                        "typeof draft !== 'undefined' && draft?.brightness === 37 && draftOrigin?.id === 'noise'",
                    )
                    .as_deref()
                        == Ok("true")
            })
        },
    )?;
    assert_eq!(state.editor_window.get(), editor);
    assert_eq!(std::fs::read(&draft_path).unwrap(), committed);
    let replacement = core(state).ok_or("No replacement WebView2 controller")?;
    let replacement_pid = browser_pid(&replacement).ok_or("No replacement browser PID")?;
    eval(
        &replacement,
        "draft.brightness=47; editDraft(); flushPreview()",
    )?;
    wait(
        state,
        "replacement draft IPC write and advancing RGB frames",
        || {
            draft_brightness() == Some(47)
                && rgb(state).is_some_and(|(_, output, _)| output.submitted > during.1.submitted)
        },
    )?;
    let after = rgb(state).unwrap();
    assert_same_rgb(&during, &after);
    println!(
        "WebView2 browser {replacement_pid} restored the byte-identical draft, accepted a new edit, and kept RGB generation {} at {} submissions",
        after.1.generation, after.1.submitted
    );
    Ok(())
}

fn assert_same_rgb(before: &(usize, Snapshot, Scene), after: &(usize, Snapshot, Scene)) {
    assert_eq!(before.0, after.0, "Runtime identity changed");
    assert_eq!(
        before.1.generation, after.1.generation,
        "RGB generation changed"
    );
    assert_eq!(before.2, after.2, "Active scene changed");
    assert!(after.1.submitted > before.1.submitted);
    assert!(after.1.last_submitted.unwrap().sequence > before.1.last_submitted.unwrap().sequence);
}
