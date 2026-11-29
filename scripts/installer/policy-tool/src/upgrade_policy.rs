use crate::{
    Apartment, MAX_PRIVILEGED_ENTRIES, Ownership, Policy, canonical_sid, display_error, hash_pin,
    install::{RuntimeFiles, read_payload},
    private_entry, read_policy_state, validate_scheduler_root_acl, validate_task,
    windows_protected_path::protected_chain,
};
use std::{
    fs, io,
    path::Path,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{VARIANT_FALSE, VARIANT_TRUE},
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            TaskScheduler::{
                IRegisteredTask, ITaskFolder, ITaskService, TASK_ENUM_HIDDEN, TASK_STATE,
                TASK_STATE_DISABLED, TASK_STATE_QUEUED, TASK_STATE_READY, TASK_STATE_RUNNING,
                TaskScheduler,
            },
            Variant::VARIANT,
        },
    },
    core::{BSTR, HRESULT},
};

const TASK_PREFIX: &str = "Prismestra-Backend-";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ManagedState {
    Absent,
    Intent,
    Provisioning,
    Active,
}

struct TaskRoot {
    folder: ITaskFolder,
    _apartment: Apartment,
}

impl TaskRoot {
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
            let folder = service
                .GetFolder(&BSTR::from("\\"))
                .map_err(display_error)?;
            Ok(Self {
                folder,
                _apartment: apartment,
            })
        }
    }

    fn managed_task(&self, owner: Option<&str>) -> Result<Option<IRegisteredTask>, String> {
        let expected = owner.map(|sid| format!("{TASK_PREFIX}{sid}"));
        let tasks = unsafe { self.folder.GetTasks(TASK_ENUM_HIDDEN.0) }.map_err(display_error)?;
        let count = unsafe { tasks.Count() }.map_err(display_error)?;
        if !(0..=MAX_PRIVILEGED_ENTRIES as i32).contains(&count) {
            return Err("The root task folder exceeds verification limits.".into());
        }
        let mut seen = false;
        for index in 1..=count {
            let task = unsafe { tasks.get_Item(&VARIANT::from(index)) }.map_err(display_error)?;
            let name = unsafe { task.Name() }.map_err(display_error)?;
            let name = name.to_string();
            if !name
                .get(..TASK_PREFIX.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(TASK_PREFIX))
            {
                continue;
            }
            if expected.as_deref() != Some(name.as_str()) || seen {
                return Err("A conflicting Prismestra backend task is registered.".into());
            }
            validate_task_path(&task, &name)?;
            seen = true;
        }

        let Some(name) = expected else {
            return Ok(None);
        };
        // Direct lookup also catches a selected task that was omitted or changed during enumeration.
        let task = self.get_task(&name)?;
        if task.is_some() != seen {
            return Err("The Prismestra backend task could not be enumerated reliably.".into());
        }
        Ok(task)
    }

    fn get_task(&self, name: &str) -> Result<Option<IRegisteredTask>, String> {
        match unsafe { self.folder.GetTask(&BSTR::from(name)) } {
            Err(error) if error.code() == HRESULT(0x80070002_u32 as i32) => Ok(None),
            Err(error) => Err(display_error(error)),
            Ok(task) => {
                if unsafe { task.Name() }.map_err(display_error)? != name {
                    return Err("The Prismestra backend task name changed.".into());
                }
                validate_task_path(&task, name)?;
                Ok(Some(task))
            }
        }
    }

    fn owned_task(&self, owner: &str, install: &Path) -> Result<IRegisteredTask, String> {
        let task = self
            .get_task(&format!("{TASK_PREFIX}{owner}"))?
            .ok_or("The confirmed Prismestra backend task disappeared.")?;
        validate_upgrade_task(&task, owner, install)?;
        Ok(task)
    }

    fn verify_folder_acl(&self) -> Result<(), String> {
        // SetEnabled addresses the task by path, so protect against replacement through its parent.
        let descriptor = unsafe { self.folder.GetSecurityDescriptor(7) }.map_err(display_error)?;
        validate_scheduler_root_acl(&descriptor)
    }
}

fn validate_task_path(task: &IRegisteredTask, name: &str) -> Result<(), String> {
    let path = unsafe { task.Path() }.map_err(display_error)?;
    if path.to_string().strip_prefix('\\') != Some(name) {
        return Err("Expected the Prismestra backend task in the root task folder.".into());
    }
    Ok(())
}

fn validate_upgrade_task(
    task: &IRegisteredTask,
    owner: &str,
    install: &Path,
) -> Result<(), String> {
    validate_task(task, owner, install)?;
    let mut allow_demand_start = VARIANT_FALSE;
    unsafe {
        task.Definition()
            .and_then(|definition| definition.Settings())
            .and_then(|settings| settings.AllowDemandStart(&mut allow_demand_start))
            .map_err(display_error)?;
    }
    // A ready task can report success from Run without starting its action.
    if allow_demand_start != VARIANT_TRUE {
        return Err("The Prismestra backend task does not allow on-demand startup.".into());
    }
    Ok(())
}

fn inspect_policies(
    owner: Option<&str>,
    install: &Path,
    program_data: &Path,
) -> Result<(Option<Ownership>, Option<Policy>), String> {
    let policies = program_data.join("Prismestra").join("Policies");
    let anchor = crate::known_folder(&crate::FOLDERID_ProgramData)?;
    if !protected_chain(&policies, &anchor, true)? {
        return Ok((None, None));
    }

    let mut selected = None;
    for (index, entry) in fs::read_dir(&policies).map_err(display_error)?.enumerate() {
        if index >= MAX_PRIVILEGED_ENTRIES {
            return Err("The protected Policies directory exceeds verification limits.".into());
        }
        let entry = entry.map_err(display_error)?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("S-1-"))
        {
            continue;
        }
        if owner == Some(name.as_ref()) && selected.is_none() {
            selected = Some(entry.path());
            continue;
        }
        // A protected configuration alone can survive an unsuccessful policy
        // provision or be imported ahead of Setup. Ownership requires metadata
        // or a registered task; the read-only check leaves that data in place.
        let path = entry.path();
        if !private_entry(&path)? {
            return Err("Expected a protected Prismestra policy directory.".into());
        }
        for file in ["installation.json", "policy.json"] {
            match fs::symlink_metadata(path.join(file)) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(display_error(error)),
                Ok(_) => {
                    return Err(
                        "A conflicting Prismestra policy owner exists in ProgramData.".into(),
                    );
                }
            }
        }
    }
    match (owner, selected) {
        (Some(sid), Some(path)) => read_policy_state(sid, install, &path),
        _ => Ok((None, None)),
    }
}

fn runnable(state: TASK_STATE) -> bool {
    [TASK_STATE_READY, TASK_STATE_QUEUED, TASK_STATE_RUNNING].contains(&state)
}

fn disabled_and_idle(task: &IRegisteredTask) -> Result<bool, String> {
    unsafe {
        Ok(task.Enabled().map_err(display_error)? == VARIANT_FALSE
            && task.State().map_err(display_error)? == TASK_STATE_DISABLED
            && task
                .GetInstances(0)
                .and_then(|instances| instances.Count())
                .map_err(display_error)?
                == 0
            && task.State().map_err(display_error)? == TASK_STATE_DISABLED
            && task.Enabled().map_err(display_error)? == VARIANT_FALSE)
    }
}

fn verify_payload(
    install: &Path,
    record: &Ownership,
    policy: Option<&Policy>,
    runtime_files: RuntimeFiles,
) -> Result<(), String> {
    let (app, runtime) = read_payload(install, runtime_files)?;
    if app != record.app_sha256
        || policy.is_some_and(|policy| app != policy.app_sha256 || runtime != policy.runtime_sha256)
    {
        return Err("The installed application or OpenRGB runtime differs from its policy.".into());
    }
    Ok(())
}

pub(super) fn inspect(
    owner: Option<&str>,
    install: &Path,
    program_data: &Path,
    recovering: bool,
    runtime_files: RuntimeFiles,
) -> Result<ManagedState, String> {
    if let Some(sid) = owner
        && canonical_sid(sid)? != sid
    {
        return Err("Expected a canonical Prismestra policy owner SID.".into());
    }
    let (record, policy) = inspect_policies(owner, install, program_data)?;
    let scheduler = TaskRoot::connect()?;
    let task = scheduler.managed_task(owner)?;
    match (owner, record, policy, task) {
        (None, None, None, None) => Ok(ManagedState::Absent),
        (Some(_), _, None, None) => Ok(ManagedState::Intent),
        (Some(sid), Some(record), policy, Some(task)) => {
            scheduler.verify_folder_acl()?;
            validate_upgrade_task(&task, sid, install)?;
            if record
                .previous_app_sha256
                .as_deref()
                .is_some_and(|pin| !hash_pin(pin))
            {
                return Err("The Prismestra ownership record has an invalid previous pin.".into());
            }
            let enabled = unsafe { task.Enabled() }.map_err(display_error)?;
            let state = unsafe { task.State() }.map_err(display_error)?;
            let managed = if enabled == VARIANT_TRUE && runnable(state) && policy.is_some() {
                ManagedState::Active
            } else if enabled == VARIANT_FALSE
                && record.first_provision_pending
                && disabled_and_idle(&task)?
            {
                ManagedState::Provisioning
            } else if recovering
                && enabled == VARIANT_FALSE
                && (state == TASK_STATE_DISABLED || runnable(state))
                && policy.is_some()
            {
                ManagedState::Active
            } else {
                return Err(
                    "The Prismestra backend task state does not match its protected policy.".into(),
                );
            };
            // A matching protected upgrade journal checks the mixed old and new bytes separately.
            if !recovering {
                verify_payload(install, &record, policy.as_ref(), runtime_files)?;
            }
            Ok(managed)
        }
        _ => Err("The Prismestra installation record, policy, and backend task disagree.".into()),
    }
}

pub(super) fn quiesce(owner: &str, install: &Path) -> Result<(), String> {
    let scheduler = TaskRoot::connect()?;
    scheduler.verify_folder_acl()?;
    let task = scheduler.owned_task(owner, install)?;
    if unsafe { task.Enabled() }.map_err(display_error)? != VARIANT_FALSE {
        unsafe { task.SetEnabled(VARIANT_FALSE) }.map_err(display_error)?;
    }

    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        let task = scheduler.owned_task(owner, install)?;
        if disabled_and_idle(&task)? {
            return Ok(());
        }
        let state = unsafe { task.State() }.map_err(display_error)?;
        if unsafe { task.Enabled() }.map_err(display_error)? != VARIANT_FALSE
            || !(state == TASK_STATE_DISABLED || runnable(state))
            || Instant::now() >= deadline
        {
            return Err("The confirmed Prismestra backend is still closing or unavailable.".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

pub(super) fn resume(owner: &str, install: &Path) -> Result<(), String> {
    let scheduler = TaskRoot::connect()?;
    scheduler.verify_folder_acl()?;
    let task = scheduler.owned_task(owner, install)?;
    if unsafe { task.Enabled() }.map_err(display_error)? != VARIANT_TRUE {
        unsafe { task.SetEnabled(VARIANT_TRUE) }.map_err(display_error)?;
    }
    let task = scheduler.owned_task(owner, install)?;
    if unsafe { task.Enabled() }.map_err(display_error)? != VARIANT_TRUE
        || !runnable(unsafe { task.State() }.map_err(display_error)?)
    {
        return Err("The confirmed Prismestra backend task is unavailable after enabling.".into());
    }
    Ok(())
}
