use std::{os::windows::ffi::OsStrExt, path::Path};

#[path = "setup_run_key.rs"]
mod setup_run_key;

const RUN_VALUE_NAME: &str = "Prismestra";

pub(super) fn set(executable: &Path, namespace: Option<&str>, enable: bool) -> Result<i32, String> {
    if enable && namespace.is_none() {
        // Production Setup registers startup through its installed task policy.
        return Ok(2);
    }
    let name = namespace.map_or_else(
        || RUN_VALUE_NAME.into(),
        |ns| format!("Prismestra-Test-{ns}"),
    );
    let path: Vec<_> = executable.as_os_str().encode_wide().collect();
    let command = setup_run_key::command(&path);
    crate::app::installed_policy::with_setup_user(|sid| {
        let sid: Vec<_> = sid.encode_utf16().collect();
        setup_run_key::set(&sid, &name, &command, enable)
            .map_err(|error| format!("Setup startup registry: {error}"))
    })
}

pub(crate) fn preference(window: usize, enable: Option<bool>) -> (Option<bool>, Option<String>) {
    match preference_inner(window, enable) {
        Ok(value) => value,
        Err(message) => (None, Some(message)),
    }
}

fn preference_inner(
    window: usize,
    enable: Option<bool>,
) -> Result<(Option<bool>, Option<String>), String> {
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    let executable = std::env::current_exe()
        .and_then(|path| super::checked_local_path(&path))
        .map_err(|error| error.to_string())?;
    let manifest = super::Manifest::read(&executable)?;
    if manifest.data_namespace.is_some() {
        return Err("Sign-in startup is unavailable in a test installation.".into());
    }
    let tool = super::super::installed_policy::startup_policy_tool(&executable)?;
    let sid = super::super::installed_policy::process_user_sid(unsafe { GetCurrentProcess() })?;
    let legacy_sid: Vec<_> = sid.encode_utf16().collect();
    let path: Vec<_> = executable.as_os_str().encode_wide().collect();
    let legacy_command = setup_run_key::command(&path);
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
        .ok()
        .map_err(|error| error.to_string())?;
    let _apartment = Apartment;

    let change = |enabled| -> Result<(), String> {
        run_startup_policy(window, &tool, &sid, enabled)?;
        if !enabled {
            setup_run_key::set(&legacy_sid, RUN_VALUE_NAME, &legacy_command, false)
                .map_err(|error| format!("Sign-in startup registry: {error}"))?;
        }
        Ok(())
    };
    let change_error = enable.and_then(|enabled| change(enabled).err());
    let reported = reported_task_preference(&executable, &sid).and_then(|task_enabled| {
        setup_run_key::contains(&legacy_sid, RUN_VALUE_NAME, &legacy_command)
            .map(|legacy_enabled| task_enabled || legacy_enabled)
            .map_err(|error| format!("Sign-in startup registry: {error}"))
    });
    match reported {
        Ok(enabled) => {
            let mismatch = enable.is_some_and(|requested| requested != enabled);
            Ok((
                Some(enabled),
                change_error.or_else(|| {
                    mismatch.then(|| "Windows did not apply the requested setting.".into())
                }),
            ))
        }
        Err(error) => Ok((None, Some(change_error.unwrap_or(error)))),
    }
}

fn reported_task_preference(executable: &Path, sid: &str) -> Result<bool, String> {
    use windows::{
        Win32::{
            Foundation::VARIANT_TRUE,
            System::{
                Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
                TaskScheduler::{IExecAction, ITaskService, TASK_TRIGGER_LOGON, TaskScheduler},
                Variant::VARIANT,
            },
        },
        core::{BSTR, HRESULT, Interface},
    };

    let read = || -> windows::core::Result<_> {
        unsafe {
            let service: ITaskService =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let empty = VARIANT::default();
            service.Connect(&empty, &empty, &empty, &empty)?;
            let folder = service.GetFolder(&BSTR::from("\\"))?;
            let task = match folder.GetTask(&BSTR::from(format!("Prismestra-Startup-{sid}"))) {
                Ok(task) => task,
                Err(error) if error.code() == HRESULT(0x80070002_u32 as i32) => return Ok(None),
                Err(error) => return Err(error),
            };
            let definition = task.Definition()?;
            let triggers = definition.Triggers()?;
            let mut trigger_count = 0;
            triggers.Count(&mut trigger_count)?;
            if trigger_count != 1 {
                return Ok(Some((false, false)));
            }
            let trigger = triggers.get_Item(1)?;
            let mut trigger_type = Default::default();
            trigger.Type(&mut trigger_type)?;
            let mut trigger_enabled = Default::default();
            trigger.Enabled(&mut trigger_enabled)?;
            if trigger_type != TASK_TRIGGER_LOGON {
                return Ok(Some((false, false)));
            }
            let actions = definition.Actions()?;
            let mut count = 0;
            actions.Count(&mut count)?;
            if count != 1 {
                return Ok(Some((false, false)));
            }
            let action: IExecAction = actions.get_Item(1)?.cast()?;
            let mut path = BSTR::new();
            let mut arguments = BSTR::new();
            action.Path(&mut path)?;
            action.Arguments(&mut arguments)?;
            let valid = arguments == "--installed --autostart"
                && super::checked_local_path(Path::new(&path.to_string()))
                    .is_ok_and(|path| path == executable);
            Ok(Some((
                valid,
                task.Enabled()? == VARIANT_TRUE && trigger_enabled == VARIANT_TRUE,
            )))
        }
    };
    match read().map_err(|error| format!("Task Scheduler: {error}"))? {
        None => Ok(false),
        Some((true, enabled)) => Ok(enabled),
        Some((false, _)) => {
            Err("The existing startup task does not match installed Prismestra.".into())
        }
    }
}

fn run_startup_policy(window: usize, tool: &Path, sid: &str, enabled: bool) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;
    use std::{
        io,
        mem::size_of,
        os::windows::io::{FromRawHandle, OwnedHandle},
    };
    use windows_sys::Win32::{
        Foundation::{HWND, WAIT_OBJECT_0},
        System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
        UI::{
            Shell::{
                SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::SW_HIDE,
        },
    };

    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
    let verb = wide("runas");
    let file: Vec<_> = tool.as_os_str().encode_wide().chain([0]).collect();
    let operation = if enabled {
        "--startup-enable"
    } else {
        "--startup-disable-future"
    };
    let parameters = wide(&format!("{operation} {sid}"));
    let mut launch = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        hwnd: window as HWND,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: parameters.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    if unsafe { ShellExecuteExW(&mut launch) } == 0 || launch.hProcess.is_null() {
        return Err(io::Error::last_os_error().to_string());
    }
    let process = unsafe { OwnedHandle::from_raw_handle(launch.hProcess) };
    let handle = process.as_raw_handle();
    let mut code = 0;
    if unsafe { WaitForSingleObject(handle, INFINITE) } != WAIT_OBJECT_0
        || unsafe { GetExitCodeProcess(handle, &mut code) } == 0
    {
        return Err(io::Error::last_os_error().to_string());
    }
    if code != 0 {
        return Err(format!(
            "Prismestra Setup Policy returned exit code {code}."
        ));
    }
    Ok(())
}
