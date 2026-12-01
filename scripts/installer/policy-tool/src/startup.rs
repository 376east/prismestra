use crate::{
    Apartment, MAX_PRIVILEGED_ENTRIES, OWNERSHIP_LIMIT, checked_account_sid, display_error,
    hash_pin,
    install::{
        PayloadFiles, StringVariant, ensure_directory, verify_app_manifest, write_protected,
    },
    path_matches, principal_sid, private_entry, read_json, scheduler_descriptor,
    validate_scheduler_root_acl, win32_error,
    windows_protected_path::{
        ADMINISTRATORS, Handle, SYSTEM, protected_acl, protected_chain, sid_string,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs, io,
    mem::size_of,
    path::{Path, PathBuf},
    ptr::{addr_of, null, null_mut},
};
use windows::{
    Win32::{
        Foundation::{VARIANT_FALSE, VARIANT_TRUE},
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            TaskScheduler::{
                IExecAction, ILogonTrigger, IRegisteredTask, ITaskFolder, ITaskService,
                TASK_ACTION_EXEC, TASK_CREATE, TASK_DONT_ADD_PRINCIPAL_ACE, TASK_ENUM_HIDDEN,
                TASK_IGNORE_REGISTRATION_TRIGGERS, TASK_INSTANCES_IGNORE_NEW,
                TASK_LOGON_INTERACTIVE_TOKEN, TASK_RUNLEVEL_LUA, TASK_STATE_DISABLED,
                TASK_STATE_READY, TASK_TRIGGER_LOGON, TaskScheduler,
            },
            Variant::VARIANT,
        },
    },
    core::{BSTR, HRESULT, Interface},
};
use windows_sys::Win32::{
    Foundation::ERROR_ALREADY_EXISTS,
    Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER, GENERIC_MAPPING, GetAce, GetSecurityDescriptorControl,
        MapGenericMask, SE_DACL_PROTECTED,
    },
    Storage::FileSystem::{
        FILE_ALL_ACCESS, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    },
    System::Threading::CreateMutexW,
};

const TASK_PREFIX: &str = "Prismestra-Startup-";
const ARGUMENTS: &str = "--installed --autostart";
const DESCRIPTION_PREFIX: &str = "Prismestra installed sign-in startup: ";

pub(super) enum Operation<'a> {
    Enable(&'a str),
    Disable(&'a str),
    DisableFuture(&'a str),
    RemoveAll,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    version: u32,
    sid: String,
    executable: String,
    nonce: String,
}

impl Intent {
    fn new(sid: &str, executable: &str) -> Result<Self, String> {
        let mut nonce = [0u8; 32];
        getrandom::fill(&mut nonce).map_err(display_error)?;
        Ok(Self {
            version: 1,
            sid: sid.to_owned(),
            executable: executable.to_owned(),
            nonce: nonce.iter().map(|byte| format!("{byte:02x}")).collect(),
        })
    }

    fn read(path: &Path, sid: &str, image: &Path) -> Result<Option<Self>, String> {
        let record: Option<Self> = read_json(path, OWNERSHIP_LIMIT)?;
        if let Some(record) = &record
            && (record.version != 1
                || record.sid != sid
                || !path_matches(image, OsStr::new(&record.executable))
                || !hash_pin(&record.nonce))
        {
            return Err(format!("Invalid protected startup intent for {sid}."));
        }
        Ok(record)
    }

    fn description(&self) -> BSTR {
        BSTR::from(format!("{DESCRIPTION_PREFIX}{}", self.nonce))
    }
}

/// Serialize startup mutations even when the policy helper runs outside Setup.
fn operation_lock() -> Result<Handle, String> {
    let name: Vec<_> = "Global\\Prismestra-Setup-Startup-Policy"
        .encode_utf16()
        .chain([0])
        .collect();
    let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
    if handle.is_null() {
        return Err(win32_error());
    }
    let lock = Handle(handle);
    if io::Error::last_os_error().raw_os_error() == Some(ERROR_ALREADY_EXISTS as i32) {
        return Err("Another Prismestra startup operation is running.".into());
    }
    Ok(lock)
}

struct Scheduler {
    root: ITaskFolder,
    service: ITaskService,
    _apartment: Apartment,
}

impl Scheduler {
    fn connect() -> Result<Self, String> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(display_error)?;
            let apartment = Apartment;
            let service: ITaskService =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
                    .map_err(display_error)?;
            let empty = VARIANT::default();
            service
                .Connect(&empty, &empty, &empty, &empty)
                .map_err(display_error)?;
            let root = service
                .GetFolder(&BSTR::from("\\"))
                .map_err(display_error)?;
            validate_scheduler_root_acl(&root.GetSecurityDescriptor(7).map_err(display_error)?)?;
            Ok(Self {
                root,
                service,
                _apartment: apartment,
            })
        }
    }

    fn lookup(&self, sid: &str) -> Result<Option<IRegisteredTask>, String> {
        let name = format!("{TASK_PREFIX}{sid}");
        match unsafe { self.root.GetTask(&BSTR::from(name.as_str())) } {
            Err(error) if error.code() == HRESULT(0x80070002_u32 as i32) => Ok(None),
            Err(error) => Err(display_error(error)),
            Ok(task) => {
                if unsafe { task.Name() }.map_err(display_error)? != name.as_str()
                    || unsafe { task.Path() }
                        .map_err(display_error)?
                        .to_string()
                        .strip_prefix('\\')
                        != Some(name.as_str())
                {
                    return Err(format!("Unexpected startup task path for {sid}."));
                }
                Ok(Some(task))
            }
        }
    }

    fn owned(
        &self,
        sid: &str,
        intent: Option<&Intent>,
        install: &Path,
    ) -> Result<Option<IRegisteredTask>, String> {
        let Some(task) = self.lookup(sid)? else {
            return Ok(None);
        };
        let intent =
            intent.ok_or_else(|| format!("Startup task for {sid} has no protected intent."))?;
        validate_task(&task, intent, install)?;
        Ok(Some(task))
    }

    fn check_unbound_tasks(
        &self,
        records: &[(PathBuf, Intent)],
        image: &Path,
    ) -> Result<(), String> {
        let bound: BTreeSet<_> = records
            .iter()
            .map(|(_, intent)| intent.sid.as_str())
            .collect();
        unsafe {
            let tasks = self
                .root
                .GetTasks(TASK_ENUM_HIDDEN.0)
                .map_err(display_error)?;
            let count = tasks.Count().map_err(display_error)?;
            if !(0..=MAX_PRIVILEGED_ENTRIES as i32).contains(&count) {
                return Err("The root task folder exceeds verification limits.".into());
            }
            for index in 1..=count {
                let task = tasks
                    .get_Item(&VARIANT::from(index))
                    .map_err(display_error)?;
                let name = task.Name().map_err(display_error)?.to_string();
                let Some((prefix, sid)) = name.split_at_checked(TASK_PREFIX.len()) else {
                    continue;
                };
                if !prefix.eq_ignore_ascii_case(TASK_PREFIX)
                    || checked_account_sid(OsStr::new(sid)).is_err()
                    || bound.contains(sid)
                {
                    continue;
                }
                if resembles_installed_startup(&task, image)? {
                    return Err(format!(
                        "Prismestra startup task for {sid} has no protected intent. Restore its intent before uninstalling."
                    ));
                }
            }
        }
        Ok(())
    }

    fn create(&self, intent: &Intent, install: &Path) -> Result<(), String> {
        let directory = install
            .to_str()
            .ok_or("Expected a Unicode install directory.")?;
        let sid = &intent.sid;
        unsafe {
            let definition = self.service.NewTask(0).map_err(display_error)?;
            definition
                .RegistrationInfo()
                .and_then(|info| info.SetDescription(&intent.description()))
                .map_err(display_error)?;
            let principal = definition.Principal().map_err(display_error)?;
            principal
                .SetUserId(&BSTR::from(sid.as_str()))
                .map_err(display_error)?;
            principal
                .SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)
                .map_err(display_error)?;
            principal
                .SetRunLevel(TASK_RUNLEVEL_LUA)
                .map_err(display_error)?;
            let settings = definition.Settings().map_err(display_error)?;
            settings.SetEnabled(VARIANT_TRUE).map_err(display_error)?;
            settings
                .SetAllowDemandStart(VARIANT_FALSE)
                .map_err(display_error)?;
            settings
                .SetDisallowStartIfOnBatteries(VARIANT_FALSE)
                .map_err(display_error)?;
            settings
                .SetStopIfGoingOnBatteries(VARIANT_FALSE)
                .map_err(display_error)?;
            settings
                .SetExecutionTimeLimit(&BSTR::from("PT0S"))
                .map_err(display_error)?;
            settings
                .SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)
                .map_err(display_error)?;
            let trigger: ILogonTrigger = definition
                .Triggers()
                .and_then(|triggers| triggers.Create(TASK_TRIGGER_LOGON))
                .and_then(|trigger| trigger.cast())
                .map_err(display_error)?;
            trigger
                .SetUserId(&BSTR::from(sid.as_str()))
                .map_err(display_error)?;
            trigger.SetEnabled(VARIANT_TRUE).map_err(display_error)?;
            let action: IExecAction = definition
                .Actions()
                .and_then(|actions| actions.Create(TASK_ACTION_EXEC))
                .and_then(|action| action.cast())
                .map_err(display_error)?;
            action
                .SetPath(&BSTR::from(intent.executable.as_str()))
                .map_err(display_error)?;
            action
                .SetWorkingDirectory(&BSTR::from(directory))
                .map_err(display_error)?;
            action
                .SetArguments(&BSTR::from(ARGUMENTS))
                .map_err(display_error)?;

            let user = StringVariant::new(sid);
            let descriptor = StringVariant::new(&task_sddl(sid));
            let flags =
                TASK_CREATE.0 | TASK_DONT_ADD_PRINCIPAL_ACE.0 | TASK_IGNORE_REGISTRATION_TRIGGERS.0;
            // TASK_CREATE fails on a racing same-name task without modifying it.
            self.root
                .RegisterTaskDefinition(
                    &BSTR::from(format!("{TASK_PREFIX}{sid}")),
                    &definition,
                    flags,
                    &user.0,
                    &VARIANT::default(),
                    TASK_LOGON_INTERACTIVE_TOKEN,
                    &descriptor.0,
                )
                .map_err(display_error)?;
        }
        let task = self
            .owned(sid, Some(intent), install)?
            .ok_or("Startup task disappeared after registration.")?;
        if unsafe { task.Enabled() }.map_err(display_error)? != VARIANT_TRUE {
            return Err("Startup task was registered disabled.".into());
        }
        Ok(())
    }

    fn remove(&self, record_path: &Path, intent: &Intent, install: &Path) -> Result<(), String> {
        let sid = &intent.sid;
        if let Some(task) = self.owned(sid, Some(intent), install)? {
            require_idle(&task)?;
            unsafe {
                // Prevent a sign-in racing with deletion from starting a new instance.
                // If any instance raced with disabling, keep the intent for a retry.
                task.SetEnabled(VARIANT_FALSE).map_err(display_error)?;
            }
            let task = self
                .owned(sid, Some(intent), install)?
                .ok_or("Startup task disappeared during removal.")?;
            if unsafe { task.Enabled() }.map_err(display_error)? != VARIANT_FALSE
                || unsafe { task.State() }.map_err(display_error)? != TASK_STATE_DISABLED
            {
                return Err(format!("Could not verify disabled startup task for {sid}."));
            }
            require_idle(&task)?;
            unsafe {
                self.root
                    .DeleteTask(&BSTR::from(format!("{TASK_PREFIX}{sid}")), 0)
            }
            .map_err(display_error)?;
            if self.lookup(sid)?.is_some() {
                return Err(format!("Startup task for {sid} remained after deletion."));
            }
        }
        fs::remove_file(record_path).map_err(display_error)
    }
}

fn task_sddl(sid: &str) -> String {
    format!("O:BAG:BAD:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGX;;;{sid})")
}

fn validate_acl(sddl: &BSTR, sid: &str) -> Result<(), String> {
    let (descriptor, owner, acl) = scheduler_descriptor(sddl)?;
    unsafe {
        protected_acl(owner, acl, false, 0)?;
        let (mut control, mut revision) = (0, 0);
        if GetSecurityDescriptorControl(descriptor.0, &mut control, &mut revision) == 0
            || control & SE_DACL_PROTECTED == 0
            || (*acl).AceCount != 3
        {
            return Err("Unexpected Prismestra startup task permissions.".into());
        }
        let mut expected = [
            (SYSTEM, FILE_ALL_ACCESS),
            (ADMINISTRATORS, FILE_ALL_ACCESS),
            (sid, FILE_GENERIC_READ | FILE_GENERIC_EXECUTE),
        ];
        let mapping = GENERIC_MAPPING {
            GenericRead: FILE_GENERIC_READ,
            GenericWrite: FILE_GENERIC_WRITE,
            GenericExecute: FILE_GENERIC_EXECUTE,
            GenericAll: FILE_ALL_ACCESS,
        };
        for index in 0..3 {
            let mut entry = null_mut();
            if GetAce(acl, index, &mut entry) == 0 || entry.is_null() {
                return Err("Could not read startup task permissions.".into());
            }
            let header = &*entry.cast::<ACE_HEADER>();
            if header.AceType != 0
                || header.AceFlags != 0
                || usize::from(header.AceSize) < size_of::<ACCESS_ALLOWED_ACE>()
            {
                return Err("Unexpected startup task permission entry.".into());
            }
            let ace = &*entry.cast::<ACCESS_ALLOWED_ACE>();
            let authority = sid_string(addr_of!(ace.SidStart).cast_mut().cast())?;
            let mut mask = ace.Mask;
            MapGenericMask(&mut mask, &mapping);
            let grant = expected
                .iter_mut()
                .find(|grant| **grant == (authority.as_str(), mask))
                .ok_or("Unexpected startup task permission grant.")?;
            *grant = ("", 0);
        }
    }
    Ok(())
}

fn read_property<T: Default>(
    read: impl FnOnce(&mut T) -> windows::core::Result<()>,
) -> Result<T, String> {
    let mut value = T::default();
    read(&mut value).map_err(display_error)?;
    Ok(value)
}

fn zero_duration(duration: &BSTR) -> bool {
    duration.is_empty() || duration == "PT0S"
}

/// These signals can block uninstall, but only a protected intent proves ownership.
fn resembles_installed_startup(task: &IRegisteredTask, image: &Path) -> Result<bool, String> {
    unsafe {
        let definition = task.Definition().map_err(display_error)?;
        let info = definition.RegistrationInfo().map_err(display_error)?;
        let description = read_property(|value| info.Description(value))?;
        if description
            .to_string()
            .strip_prefix(DESCRIPTION_PREFIX)
            .is_some_and(hash_pin)
        {
            return Ok(true);
        }
        let actions = definition.Actions().map_err(display_error)?;
        let count = read_property(|value| actions.Count(value))?;
        if !(0..=MAX_PRIVILEGED_ENTRIES as i32).contains(&count) {
            return Err("The startup task exceeds action verification limits.".into());
        }
        for index in 1..=count {
            let action = actions.get_Item(index).map_err(display_error)?;
            if read_property(|value| action.Type(value))? != TASK_ACTION_EXEC {
                continue;
            }
            let action: IExecAction = action.cast().map_err(display_error)?;
            let path = read_property(|value| action.Path(value))?;
            if path_matches(image, OsStr::new(&path.to_string()))
                && read_property(|value| action.Arguments(value))? == ARGUMENTS
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn validate_task(task: &IRegisteredTask, intent: &Intent, install: &Path) -> Result<(), String> {
    unsafe {
        validate_acl(
            &task.GetSecurityDescriptor(7).map_err(display_error)?,
            &intent.sid,
        )?;
        let definition = task.Definition().map_err(display_error)?;
        let info = definition.RegistrationInfo().map_err(display_error)?;
        let principal = definition.Principal().map_err(display_error)?;
        let principal_id = read_property(|value| principal.UserId(value))?;
        if read_property(|value| info.Description(value))? != intent.description()
            || principal_sid(&principal_id)? != intent.sid
            || read_property(|value| principal.LogonType(value))? != TASK_LOGON_INTERACTIVE_TOKEN
            || read_property(|value| principal.RunLevel(value))? != TASK_RUNLEVEL_LUA
        {
            return Err(format!(
                "Startup task authority differs for {}.",
                intent.sid
            ));
        }
        let triggers = definition.Triggers().map_err(display_error)?;
        if read_property(|value| triggers.Count(value))? != 1 {
            return Err("Expected one Prismestra sign-in trigger.".into());
        }
        let trigger = triggers.get_Item(1).map_err(display_error)?;
        if read_property(|value| trigger.Type(value))? != TASK_TRIGGER_LOGON {
            return Err("Unexpected Prismestra sign-in trigger type.".into());
        }
        let trigger: ILogonTrigger = trigger.cast().map_err(display_error)?;
        let trigger_id = read_property(|value| trigger.UserId(value))?;
        let repetition = trigger.Repetition().map_err(display_error)?;
        if principal_sid(&trigger_id)? != intent.sid
            || read_property(|value| trigger.Enabled(value))? != VARIANT_TRUE
            || !read_property(|value| trigger.StartBoundary(value))?.is_empty()
            || !read_property(|value| trigger.EndBoundary(value))?.is_empty()
            || !zero_duration(&read_property(|value| trigger.Delay(value))?)
            || !read_property(|value| repetition.Interval(value))?.is_empty()
        {
            return Err(format!("Startup task trigger differs for {}.", intent.sid));
        }
        let actions = definition.Actions().map_err(display_error)?;
        if read_property(|value| actions.Count(value))? != 1 {
            return Err("Expected one Prismestra startup action.".into());
        }
        let action = actions.get_Item(1).map_err(display_error)?;
        if read_property(|value| action.Type(value))? != TASK_ACTION_EXEC {
            return Err("Unexpected Prismestra startup action type.".into());
        }
        let action: IExecAction = action.cast().map_err(display_error)?;
        let expected = install.join("Prismestra.exe");
        if !path_matches(
            &expected,
            OsStr::new(&read_property(|value| action.Path(value))?.to_string()),
        ) || !path_matches(
            install,
            OsStr::new(&read_property(|value| action.WorkingDirectory(value))?.to_string()),
        ) || read_property(|value| action.Arguments(value))? != ARGUMENTS
        {
            return Err("Startup task action differs from the fixed installed app.".into());
        }
        let settings = definition.Settings().map_err(display_error)?;
        for flag in [
            read_property(|value| settings.AllowDemandStart(value))?,
            read_property(|value| settings.DisallowStartIfOnBatteries(value))?,
            read_property(|value| settings.StopIfGoingOnBatteries(value))?,
            read_property(|value| settings.RunOnlyIfIdle(value))?,
            read_property(|value| settings.RunOnlyIfNetworkAvailable(value))?,
            read_property(|value| settings.StartWhenAvailable(value))?,
            read_property(|value| settings.WakeToRun(value))?,
        ] {
            if flag != VARIANT_FALSE {
                return Err("Unexpected Prismestra startup task conditions.".into());
            }
        }
        let enabled = read_property(|value| settings.Enabled(value))?;
        if ![VARIANT_FALSE, VARIANT_TRUE].contains(&enabled)
            || read_property(|value| settings.ExecutionTimeLimit(value))? != "PT0S"
            || read_property(|value| settings.MultipleInstances(value))?
                != TASK_INSTANCES_IGNORE_NEW
            || read_property(|value| settings.RestartCount(value))? != 0
        {
            return Err("Unexpected Prismestra startup task settings.".into());
        }
    }
    Ok(())
}

fn require_idle(task: &IRegisteredTask) -> Result<(), String> {
    unsafe {
        let idle = |state| [TASK_STATE_READY, TASK_STATE_DISABLED].contains(&state);
        if !idle(task.State().map_err(display_error)?)
            || task
                .GetInstances(0)
                .and_then(|instances| instances.Count())
                .map_err(display_error)?
                != 0
            || !idle(task.State().map_err(display_error)?)
        {
            return Err(
                "A Prismestra sign-in task is active. Exit Prismestra in that session and retry."
                    .into(),
            );
        }
    }
    Ok(())
}

fn read_all(home: &Path, image: &Path) -> Result<Vec<(PathBuf, Intent)>, String> {
    let mut records = Vec::new();
    for (index, entry) in fs::read_dir(home).map_err(display_error)?.enumerate() {
        if index >= MAX_PRIVILEGED_ENTRIES {
            return Err("The protected Startup directory exceeds verification limits.".into());
        }
        let path = entry.map_err(display_error)?.path();
        let Some(sid) = path.file_stem().and_then(OsStr::to_str) else {
            continue;
        };
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            || !sid
                .get(..4)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("S-1-"))
        {
            continue;
        }
        let sid = checked_account_sid(OsStr::new(sid))?;
        let intent = Intent::read(&path, sid, image)?
            .ok_or("Startup intent disappeared during preflight.")?;
        records.push((path, intent));
    }
    Ok(records)
}

pub(super) fn run(
    operation: Operation<'_>,
    install: &Path,
    program_data: &Path,
) -> Result<(), String> {
    let image = install.join("Prismestra.exe");
    if private_entry(&install.join("Prismestra-Setup-Policy.exe"))? {
        return Err("Expected a protected installed Setup policy tool.".into());
    }
    if matches!(operation, Operation::RemoveAll) {
        verify_app_manifest(install, PayloadFiles::AllowMissing)?;
    } else if private_entry(&image)? {
        return Err(format!(
            "Expected a protected installed file: {}",
            image.display()
        ));
    }
    let _lock = operation_lock()?;
    let product = program_data.join("Prismestra");
    let home = product.join("Startup");
    let exists = protected_chain(&home, program_data, true)?;
    if exists && !private_entry(&home)? {
        return Err("Expected a protected Startup directory.".into());
    }
    match operation {
        Operation::Enable(sid) => {
            let scheduler = Scheduler::connect()?;
            let path = home.join(format!("{sid}.json"));
            let record = if exists {
                Intent::read(&path, sid, &image)?
            } else {
                None
            };
            if let Some(task) = scheduler.owned(sid, record.as_ref(), install)? {
                unsafe {
                    let enabled = task.Enabled().map_err(display_error)?;
                    if enabled == VARIANT_FALSE {
                        task.SetEnabled(VARIANT_TRUE).map_err(display_error)?;
                        if task.Enabled().map_err(display_error)? != VARIANT_TRUE {
                            return Err(format!("Could not enable startup task for {sid}."));
                        }
                    }
                }
                return Ok(());
            }
            let record = match record {
                Some(record) => record,
                None => {
                    ensure_directory(&product, "BU")?;
                    ensure_directory(&home, "BA")?;
                    let executable = image.to_str().ok_or("Expected a Unicode app path.")?;
                    let record = Intent::new(sid, executable)?;
                    write_protected(&path, &record, "BA", OWNERSHIP_LIMIT)?;
                    record
                }
            };
            scheduler.create(&record, install)
        }
        Operation::Disable(sid) | Operation::DisableFuture(sid) => {
            let scheduler = Scheduler::connect()?;
            let path = home.join(format!("{sid}.json"));
            let record = if exists {
                Intent::read(&path, sid, &image)?
            } else {
                None
            };
            if matches!(operation, Operation::DisableFuture(_)) {
                if let Some(task) = scheduler.owned(sid, record.as_ref(), install)? {
                    // The running resident can belong to this task. Disable its
                    // next trigger without stopping or deleting that instance.
                    unsafe {
                        task.SetEnabled(VARIANT_FALSE).map_err(display_error)?;
                        if task.Enabled().map_err(display_error)? != VARIANT_FALSE {
                            return Err("Could not disable future Prismestra launches.".into());
                        }
                    }
                }
            } else if let Some(record) = record {
                scheduler.remove(&path, &record, install)?;
            } else {
                scheduler.owned(sid, None, install)?;
            }
            Ok(())
        }
        Operation::RemoveAll => {
            let records = if exists {
                read_all(&home, &image)?
            } else {
                Vec::new()
            };
            let scheduler = Scheduler::connect()?;
            scheduler.check_unbound_tasks(&records, &image)?;
            for (_, intent) in &records {
                if let Some(task) = scheduler.owned(&intent.sid, Some(intent), install)? {
                    require_idle(&task)?;
                }
            }
            crate::startup_run::remove_loaded(&image)?;
            for (path, intent) in records {
                scheduler.remove(&path, &intent, install)?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_task_acl_requires_exact_target_read_and_execute() {
        let sid = "S-1-5-21-1-2-3-1001";
        let expected = task_sddl(sid);
        assert!(validate_acl(&BSTR::from(expected.as_str()), sid).is_ok());
        assert!(validate_acl(&BSTR::from(expected.replace("GRGX", "FRFX")), sid).is_ok());
        for altered in [
            expected.replace("GRGX", "GA"),
            expected.replace("GRGX", "GR"),
            expected.replace("D:P", "D:"),
            expected.replace("O:BA", &format!("O:{sid}")),
            expected.replace("1001", "1002"),
            format!("{expected}(A;;GR;;;BU)"),
        ] {
            assert!(validate_acl(&BSTR::from(altered), sid).is_err());
        }
    }
}
