//! Explicit, application-owned headless OpenRGB process. Never adopts a listener.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const IO_LIMIT: Duration = Duration::from_millis(100);
// Both health and inventory use the managed SDK service's read budget.
const SDK_READ_LIMIT: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(100);
// Initial detector drain can exceed three seconds; give normal cleanup time
// to finish before falling back to termination of the owned child only.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(30);

#[cfg(windows)]
mod manual_argb;
#[cfg(windows)]
pub(crate) mod provision;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    version: u32,
    enabled: bool,
    executable: PathBuf,
    config_dir: PathBuf,
    endpoint: SocketAddr,
    expected_executable_sha256: String,
    /// Opt in only for a pinned backend implementing PRISMESTRA_PARENT_PIPE=1.
    #[serde(default)]
    graceful_shutdown: bool,
}

impl Config {
    pub fn read_optional(state_dir: &Path) -> Result<Option<Self>, String> {
        let config = Self::read_saved(state_dir)?.filter(|config| config.enabled);
        #[cfg(windows)]
        if let Some(config) = &config {
            super::installed::verify_managed_bundle(state_dir, config)?;
        }
        Ok(config)
    }

    /// Endpoint classification only. A launch still reads and validates the full policy.
    #[cfg(windows)]
    pub(crate) fn read_for_admission(state_dir: &Path) -> Result<Option<Self>, String> {
        Self::read_saved_with(state_dir, Self::validate_fields)
    }

    #[cfg(windows)]
    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    #[cfg(windows)]
    pub(super) fn executable(&self) -> &Path {
        &self.executable
    }

    fn read_saved(state_dir: &Path) -> Result<Option<Self>, String> {
        Self::read_saved_with(state_dir, Self::validate)
    }

    fn read_saved_with(
        state_dir: &Path,
        validate: impl FnOnce(&Self) -> Result<(), String>,
    ) -> Result<Option<Self>, String> {
        let path = state_dir.join("managed-openrgb.json");
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("Managed OpenRGB config: {e}")),
            Ok(_) => {}
        }
        local_path(&path)?;
        let file = regular_file(&path)?;
        if file.metadata().map_err(err)?.len() > 16_384 {
            return Err("Managed OpenRGB config exceeds 16 KiB".into());
        }
        let mut bytes = Vec::new();
        file.take(16_385).read_to_end(&mut bytes).map_err(err)?;
        if bytes.len() > 16_384 {
            return Err("Managed OpenRGB config exceeds 16 KiB".into());
        }
        let config: Self =
            serde_json::from_slice(&bytes).map_err(|e| format!("Managed OpenRGB config: {e}"))?;
        validate(&config)?;
        Ok(Some(config))
    }

    pub fn endpoint(&self) -> SocketAddr {
        self.endpoint
    }

    /// An elevated task's immutable arguments authorize one backend identity;
    /// writable state must never redirect that authority to another executable.
    pub fn require_identity(
        &self,
        expected_executable: &Path,
        expected_sha: &str,
    ) -> Result<(), String> {
        local_path(expected_executable)?;
        let actual = fs::canonicalize(&self.executable).map_err(err)?;
        let expected = fs::canonicalize(expected_executable).map_err(err)?;
        let path_matches = actual == expected
            || actual
                .to_string_lossy()
                .eq_ignore_ascii_case(&expected.to_string_lossy());
        if !path_matches
            || !self
                .expected_executable_sha256
                .eq_ignore_ascii_case(expected_sha)
        {
            return Err(
                "Managed OpenRGB configuration differs from authorized task identity".into(),
            );
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), String> {
        self.validate_fields()?;
        #[cfg(windows)]
        if !self
            .executable
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return Err("Managed OpenRGB executable must have an .exe extension".into());
        }
        local_path(&self.executable)?;
        local_path(&self.config_dir)?;
        if !self.config_dir.is_dir() {
            return Err("Managed OpenRGB config_dir must exist".into());
        }
        Ok(())
    }

    fn validate_fields(&self) -> Result<(), String> {
        if self.version != 1 || !self.endpoint.ip().is_loopback() || self.endpoint.port() == 0 {
            return Err(
                "Managed OpenRGB requires version 1 and an explicit loopback endpoint".into(),
            );
        }
        if self.expected_executable_sha256.len() != 64
            || !self
                .expected_executable_sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
        {
            return Err("Managed OpenRGB requires an explicit SHA-256 pin".into());
        }
        Ok(())
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn local_path(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("Managed OpenRGB paths must be absolute local paths".into());
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return Err("Managed OpenRGB network/device paths are forbidden".into());
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetDriveTypeW(root: *const u16) -> u32;
        }
        let drive = match path.components().next() {
            Some(Component::Prefix(p)) => match p.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => d,
                _ => unreachable!(),
            },
            _ => unreachable!(),
        };
        let root = [drive as u16, b':' as u16, b'\\' as u16, 0];
        if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6) {
            return Err("Managed OpenRGB paths must use a local disk".into());
        }
        // Reject junctions as well as symbolic links, including ancestor directories.
        use std::os::windows::fs::MetadataExt;
        for ancestor in path.ancestors() {
            if ancestor.as_os_str().is_empty() {
                continue;
            }
            if fs::symlink_metadata(ancestor)
                .map_err(err)?
                .file_attributes()
                & 0x400
                != 0
            {
                return Err("Managed OpenRGB reparse paths are forbidden".into());
            }
        }
    }
    Ok(())
}

fn regular_file(path: &Path) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1).custom_flags(0x0020_0000); // read sharing only; OPEN_REPARSE_POINT
    }
    let file = options.open(path).map_err(err)?;
    if !file.metadata().map_err(err)?.is_file()
        || fs::symlink_metadata(path)
            .map_err(err)?
            .file_type()
            .is_symlink()
    {
        return Err("Managed OpenRGB requires regular files".into());
    }
    Ok(file)
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub ready_generation: u64,
    pub detail: String,
    pub ready: bool,
    pub backend_pid: Option<u32>,
    pub(super) populated_inventory_at: Option<Instant>,
}

impl Snapshot {
    pub(super) fn has_recent_inventory(&self) -> bool {
        self.ready
            && self
                .populated_inventory_at
                .is_some_and(|at| at.elapsed() <= Duration::from_secs(10))
    }
}

struct Shared {
    snapshot: Mutex<Snapshot>,
    cancel: AtomicBool,
    restarting: AtomicBool,
    wake: Condvar,
    gate: Mutex<()>,
    #[cfg(windows)]
    argb: Mutex<manual_argb::Queue>,
}

pub struct Manager {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<bool>>,
    endpoint: SocketAddr,
    #[cfg(windows)]
    installed: bool,
    // Installed helpers retain admission through their terminal journal.
    // Direct backends keep the lock on the worker, as before.
    _ownership_lock: Option<File>,
}

struct InstalledLaunch {
    windows: PathBuf,
    system: PathBuf,
    outbox: PathBuf,
}

impl Manager {
    pub fn start(config: Config) -> Result<Self, String> {
        Self::start_inner(config, None, || Ok(()))
    }

    #[cfg(windows)]
    pub(super) fn start_installed(
        policy: &super::installed_policy::InstalledPolicy,
        before_launch: impl FnOnce() -> Result<(), String>,
    ) -> Result<Self, String> {
        let (windows, system) = super::installed_policy::windows_dirs()?;
        let config = Config {
            version: 1,
            enabled: true,
            executable: policy.backend.clone(),
            config_dir: policy.config_dir.clone(),
            endpoint: policy.endpoint,
            expected_executable_sha256: policy.backend_sha256.clone(),
            graceful_shutdown: true,
        };
        Self::start_inner(
            config,
            Some(InstalledLaunch {
                windows,
                system,
                outbox: policy.outbox.clone(),
            }),
            before_launch,
        )
    }

    fn start_inner(
        config: Config,
        installed: Option<InstalledLaunch>,
        before_launch: impl FnOnce() -> Result<(), String>,
    ) -> Result<Self, String> {
        config.validate()?;
        if !config.enabled {
            return Err("Managed OpenRGB is disabled".into());
        }
        #[cfg(not(windows))]
        return Err("Managed OpenRGB process ownership requires Windows".into());
        #[cfg(windows)]
        {
            use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
            let lock_dir = installed
                .as_ref()
                .map_or(&config.config_dir, |authority| &authority.outbox);
            let lock_path = lock_dir.join("prismestra-manager.lock");
            // A persistent file, but its exclusive open handle is the lock. Never delete it.
            let lock = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .share_mode(0)
                .custom_flags(0x0020_0000)
                .open(&lock_path)
                .map_err(|e| format!("Managed OpenRGB ownership lock: {e}"))?;
            if !lock.metadata().map_err(err)?.is_file()
                || fs::symlink_metadata(&lock_path)
                    .map_err(err)?
                    .file_attributes()
                    & 0x400
                    != 0
            {
                return Err("Managed OpenRGB ownership lock is not a regular local file".into());
            }
            let shared = Arc::new(Shared {
                snapshot: Mutex::new(Snapshot {
                    detail: "Managed OpenRGB starting".into(),
                    ..Snapshot::default()
                }),
                cancel: AtomicBool::new(false),
                restarting: AtomicBool::new(true),
                wake: Condvar::new(),
                gate: Mutex::new(()),
                argb: Mutex::default(),
            });
            let state = shared.clone();
            let endpoint = config.endpoint;
            let (worker_lock, ownership_lock) = if installed.is_some() {
                (None, Some(lock))
            } else {
                (Some(lock), None)
            };
            before_launch()?;
            let protected = installed.is_some();
            let worker = thread::Builder::new()
                .name("managed-openrgb".into())
                .spawn(move || {
                    let _lock = worker_lock;
                    run(config, installed.as_ref(), &state)
                })
                .map_err(err)?;
            Ok(Self {
                shared,
                worker: Some(worker),
                endpoint,
                installed: protected,
                _ownership_lock: ownership_lock,
            })
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.shared
            .snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    #[cfg(windows)]
    pub(super) fn queue_argb(
        &self,
        sequence: u64,
        pid: u32,
        generation: u64,
        request: crate::transport::openrgb::ZoneSizeRequest,
    ) -> bool {
        let current = self.snapshot();
        if !self.installed
            || !self.shared.restarting.load(Ordering::SeqCst)
            || self.shared.cancel.load(Ordering::SeqCst)
            || !current.ready
            || (current.backend_pid, current.ready_generation) != (Some(pid), generation)
        {
            return false;
        }
        self.shared
            .argb
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .submit(manual_argb::Job {
                sequence,
                pid,
                generation,
                request,
            })
    }

    #[cfg(windows)]
    pub(super) fn argb_result(&self) -> Option<(u64, Result<String, ()>)> {
        self.shared
            .argb
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .result
            .clone()
    }

    pub(crate) fn guard(&self) -> crate::runtime::output::SocketGuard {
        let state = self.shared.clone();
        let endpoint = self.endpoint;
        Arc::new(move |socket| {
            let current_owner = || {
                let snapshot = state.snapshot.lock().unwrap_or_else(|p| p.into_inner());
                if state.cancel.load(Ordering::SeqCst) || !snapshot.ready {
                    return Err(format!("Managed OpenRGB is not ready: {}", snapshot.detail));
                }
                let pid = snapshot
                    .backend_pid
                    .ok_or("Managed OpenRGB child is missing")?;
                Ok((pid, snapshot.ready_generation))
            };
            let expected = current_owner()?;
            if sdk_endpoint_owner(endpoint, socket)? != Some(expected.0) {
                let reason = if socket.is_some() {
                    "Managed OpenRGB connection ownership changed"
                } else {
                    "Managed OpenRGB listener ownership changed"
                };
                return Err(reason.into());
            }
            if socket.is_some() && current_owner()? != expected {
                return Err("Managed OpenRGB changed while checking the connection".into());
            }
            Ok(())
        })
    }

    /// Keep the owned backend alive while outputs drain, but forbid all respawns.
    pub fn stop_restarting(&self) {
        let _gate = self.shared.gate.lock().unwrap_or_else(|p| p.into_inner());
        self.shared.restarting.store(false, Ordering::SeqCst);
        self.shared.wake.notify_all();
    }

    /// Signal the owner worker without waiting for the child to shut down.
    pub(super) fn request_stop(&self) {
        self.shared.cancel.store(true, Ordering::SeqCst);
        self.shared.wake.notify_all();
    }
    pub(super) fn stop_and_confirm(&mut self) -> bool {
        self.request_stop();
        self.worker
            .take()
            .is_some_and(|worker| matches!(worker.join(), Ok(true)))
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        self.stop_and_confirm();
    }
}

impl Shared {
    fn lifecycle(&self, pid: u32, reason: impl std::fmt::Display) {
        let detail = format!("Managed OpenRGB child {pid}: {reason}");
        eprintln!("{detail}");
        self.detail(detail);
    }
    fn detail(&self, detail: impl Into<String>) {
        self.snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .detail = detail.into();
    }
    fn wait(&self, duration: Duration) {
        let guard = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        let _ = self.wake.wait_timeout_while(guard, duration, |_| {
            !self.cancel.load(Ordering::SeqCst) && self.restarting.load(Ordering::SeqCst)
        });
    }
}

#[derive(Default)]
struct Retry {
    failures: usize,
    starts: VecDeque<Instant>,
}

impl Retry {
    fn delay(&mut self) -> Duration {
        let secs = [1, 2, 5, 15, 30, 60][self.failures.min(5)];
        self.failures = self.failures.saturating_add(1);
        Duration::from_secs(secs)
    }
    fn permitted(&mut self, now: Instant) -> bool {
        while self
            .starts
            .front()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(600))
        {
            self.starts.pop_front();
        }
        self.starts.len() < 6
    }
}

struct OwnedChild {
    child: Child,
    running: bool,
    shutdown_grace: Duration,
    _image: File,
    #[cfg(windows)]
    _job: JobHandle,
}

#[cfg(windows)]
struct JobHandle(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
impl Drop for JobHandle {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
fn spawn_owned(command: &mut Command, image: File) -> Result<OwnedChild, String> {
    use std::os::windows::{io::AsRawHandle, process::CommandExt};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First,
                Thread32Next,
            },
            Threading::{OpenThread, ResumeThread},
        },
    };
    #[repr(C)]
    #[derive(Default)]
    struct Basic {
        process_time: i64,
        job_time: i64,
        flags: u32,
        min_working: usize,
        max_working: usize,
        active: u32,
        affinity: usize,
        priority: u32,
        scheduling: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct Extended {
        basic: Basic,
        io: [u64; 6],
        process_memory: usize,
        job_memory: usize,
        peak_process: usize,
        peak_job: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(
            attributes: *const std::ffi::c_void,
            name: *const u16,
        ) -> *mut std::ffi::c_void;
        fn SetInformationJobObject(
            job: *mut std::ffi::c_void,
            class: u32,
            info: *const std::ffi::c_void,
            bytes: u32,
        ) -> i32;
        fn AssignProcessToJobObject(
            job: *mut std::ffi::c_void,
            process: *mut std::ffi::c_void,
        ) -> i32;
    }
    let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if handle.is_null() {
        return Err(format!(
            "Create backend job: {}",
            std::io::Error::last_os_error()
        ));
    }
    let job = JobHandle(handle);
    let mut limits = Extended::default();
    limits.basic.flags = 0x2000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    if unsafe {
        SetInformationJobObject(
            job.0,
            9,
            (&limits as *const Extended).cast(),
            std::mem::size_of::<Extended>() as u32,
        )
    } == 0
    {
        return Err(format!(
            "Configure backend job: {}",
            std::io::Error::last_os_error()
        ));
    }
    // No backend instruction executes until assignment to the non-inheritable job.
    command.creation_flags(0x0800_0000 | 0x0000_0004); // CREATE_NO_WINDOW | CREATE_SUSPENDED
    let mut owned = OwnedChild {
        child: command.spawn().map_err(err)?,
        running: false,
        shutdown_grace: SHUTDOWN_GRACE,
        _image: image,
        _job: job,
    };
    if unsafe { AssignProcessToJobObject(owned._job.0, owned.child.as_raw_handle()) } == 0 {
        return Err(format!(
            "Assign backend job: {}",
            std::io::Error::last_os_error()
        ));
    }
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(format!(
            "Find suspended backend thread: {}",
            std::io::Error::last_os_error()
        ));
    }
    let snapshot = JobHandle(snapshot);
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
    let mut found = None;
    let mut next = unsafe { Thread32First(snapshot.0, &mut entry) };
    while next != 0 {
        if entry.th32OwnerProcessID == owned.child.id()
            && found.replace(entry.th32ThreadID).is_some()
        {
            return Err("Suspended backend unexpectedly has multiple threads".into());
        }
        next = unsafe { Thread32Next(snapshot.0, &mut entry) };
    }
    let id = found.ok_or("Suspended backend primary thread not found")?;
    let primary = unsafe { OpenThread(0x0002, 0, id) }; // THREAD_SUSPEND_RESUME
    if primary.is_null() {
        return Err(format!(
            "Open suspended backend thread: {}",
            std::io::Error::last_os_error()
        ));
    }
    let resumed = unsafe { ResumeThread(primary) };
    unsafe {
        CloseHandle(primary);
    }
    if resumed != 1 {
        return Err("Could not resume suspended backend exactly once".into());
    }
    owned.running = true;
    Ok(owned)
}

#[cfg(not(windows))]
fn spawn_owned(_: &mut Command, _: File) -> Result<OwnedChild, String> {
    Err("Managed backend requires Windows".into())
}
impl OwnedChild {
    fn shutdown(&mut self) -> bool {
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            return true;
        }
        let cooperative = self.running && self.child.stdin.is_some();
        // The sole parent write-end is the lease. EOF requests the component's
        // normal StopServer/ServiceShutdown/Cleanup path; never write commands.
        drop(self.child.stdin.take());
        if cooperative {
            let deadline = Instant::now() + self.shutdown_grace;
            while Instant::now() < deadline {
                match self.child.try_wait() {
                    Ok(Some(_)) => return true,
                    Ok(None) => thread::sleep(Duration::from_millis(10)),
                    Err(_) => break,
                }
            }
            eprintln!(
                "Managed OpenRGB child {}: cooperative shutdown did not finish within {:?}; terminating owned process",
                self.child.id(),
                self.shutdown_grace
            );
        }
        let _ = self.child.kill();
        let deadline = Instant::now() + Duration::from_millis(300);
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        false
    }
}

#[cfg(windows)]
impl OwnedChild {
    fn job_drained(&self) -> bool {
        #[repr(C)]
        #[derive(Default)]
        struct Accounting {
            times: [i64; 4],
            page_faults: u32,
            total_processes: u32,
            active_processes: u32,
            terminated_processes: u32,
        }

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn QueryInformationJobObject(
                job: windows_sys::Win32::Foundation::HANDLE,
                class: u32,
                info: *mut std::ffi::c_void,
                bytes: u32,
                returned: *mut u32,
            ) -> i32;
        }

        let mut accounting = Accounting::default();
        let queried = unsafe {
            QueryInformationJobObject(
                self._job.0,
                1, // JobObjectBasicAccountingInformation
                (&mut accounting as *mut Accounting).cast(),
                std::mem::size_of::<Accounting>() as u32,
                std::ptr::null_mut(),
            )
        };
        queried != 0 && accounting.active_processes == 0
    }
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn verify_image(config: &Config, state: &Shared) -> Result<File, String> {
    local_path(&config.executable)?;
    let mut file = regular_file(&config.executable)?;
    if file.metadata().map_err(err)?.len() > 512 * 1024 * 1024 {
        return Err("Managed OpenRGB image exceeds 512 MiB".into());
    }
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        if state.cancel.load(Ordering::SeqCst) || !state.restarting.load(Ordering::SeqCst) {
            return Err("Managed OpenRGB startup cancelled".into());
        }
        if Instant::now() >= deadline {
            return Err("Managed OpenRGB image verification timed out".into());
        }
        let count = file.read(&mut buf).map_err(err)?;
        if count == 0 {
            break;
        }
        hash.update(&buf[..count]);
    }
    let actual: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !actual.eq_ignore_ascii_case(&config.expected_executable_sha256) {
        return Err("Managed OpenRGB image SHA-256 mismatch".into());
    }
    Ok(file)
}

fn command(config: &Config) -> Command {
    let mut command = Command::new(&config.executable);
    command
        .args(["--server", "--server-host"])
        .arg(config.endpoint.ip().to_string())
        .arg("--server-port")
        .arg(config.endpoint.port().to_string())
        .arg("--noautoconnect")
        .arg("--config")
        .arg(&config.config_dir)
        .env_remove("PRISMESTRA_PARENT_PIPE")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if config.graceful_shutdown {
        command
            .env("PRISMESTRA_PARENT_PIPE", "1")
            .stdin(Stdio::piped());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // OpenRGB initializes its default settings/log directory before parsing
        // --config. Isolate that early access too; never rotate the user's
        // separately installed OpenRGB logs or read its settings at startup.
        command.env("APPDATA", &config.config_dir);
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW; no elevation/shell.
    }
    command
}

fn installed_command(command: &mut Command, config: &Config, launch: &InstalledLaunch) {
    // Qt and OpenRGB must not inherit the interactive account's search paths,
    // configuration, temporary directory or plugin environment.
    command
        .arg("--lighting-only")
        .current_dir(
            config
                .executable
                .parent()
                .expect("verified backend directory"),
        )
        .env_clear()
        .env("SystemRoot", &launch.windows)
        .env("WINDIR", &launch.windows)
        .env("PATH", &launch.system)
        .env("APPDATA", &config.config_dir)
        .env("LOCALAPPDATA", &config.config_dir)
        .env("USERPROFILE", &config.config_dir)
        .env("TEMP", &config.config_dir)
        .env("TMP", &config.config_dir)
        .env("PRISMESTRA_PARENT_PIPE", "1");
}

fn run(config: Config, installed: Option<&InstalledLaunch>, state: &Shared) -> bool {
    let mut retry = Retry::default();
    let mut confirmed = true;
    #[cfg(windows)]
    let mut argb: Option<(u64, manual_argb::Change, Instant)> = None;
    #[cfg(windows)]
    if installed.is_some()
        && let Err(error) = manual_argb::recover(&config.config_dir)
    {
        state.detail(error);
        return false;
    }
    while !state.cancel.load(Ordering::SeqCst) {
        #[cfg(windows)]
        if argb
            .as_ref()
            .is_some_and(|(_, _, deadline)| state.argb_cancelled() || Instant::now() >= *deadline)
        {
            let (sequence, _, _) = argb.take().unwrap();
            if let Err(error) = manual_argb::recover(&config.config_dir) {
                state.argb().fail_pending(Some(sequence), error.clone());
                state.detail(error);
                return false;
            }
            state
                .argb()
                .complete(sequence, Err("ARGB restart did not complete".into()));
        }
        if !state.restarting.load(Ordering::SeqCst) {
            state.detail("Managed OpenRGB restarts stopped");
            // Avoid a hot loop once shutdown disables respawn.
            thread::sleep(POLL);
            continue;
        }
        #[cfg(windows)]
        let applying_argb = argb.is_some();
        #[cfg(not(windows))]
        let applying_argb = false;
        if !applying_argb && !retry.permitted(Instant::now()) {
            state.detail("Managed OpenRGB crash limit: waiting 60 seconds");
            state.wait(Duration::from_secs(60));
            continue;
        }
        let image = match verify_image(&config, state) {
            Ok(image) => image,
            Err(e) => {
                state.detail(e);
                state.wait(retry.delay());
                continue;
            }
        };
        // Bind is conservative: any occupied endpoint (SDK or otherwise) forbids spawning.
        // Drop immediately before spawn; an external race cannot be adopted by us.
        match TcpListener::bind(config.endpoint) {
            Ok(listener) => drop(listener),
            Err(e) => {
                state.detail(format!(
                    "Managed OpenRGB endpoint unavailable; refusing foreign listener: {e}"
                ));
                state.wait(retry.delay());
                continue;
            }
        }
        let launch = {
            let _gate = state.gate.lock().unwrap_or_else(|p| p.into_inner());
            if state.cancel.load(Ordering::SeqCst) || !state.restarting.load(Ordering::SeqCst) {
                continue;
            }
            let mut command = command(&config);
            if let Some(launch) = installed {
                installed_command(&mut command, &config, launch);
            }
            spawn_owned(&mut command, image)
        };
        let mut owned = match launch {
            Ok(child) => child,
            Err(e) => {
                // Launch can fail after process creation and before publishing its PID.
                confirmed = false;
                state.detail(format!("Managed OpenRGB launch failed: {e}"));
                #[cfg(windows)]
                if let Some((sequence, _, _)) = argb.as_ref() {
                    state.argb().fail_pending(Some(*sequence), e.to_string());
                }
                if applying_argb {
                    // This launch may have started a child before it failed.
                    // A later protected owner can recover the durable journal.
                    return false;
                }
                state.wait(retry.delay());
                continue;
            }
        };
        if !applying_argb {
            retry.starts.push_back(Instant::now());
        }
        #[cfg(windows)]
        let rejected = argb.take().and_then(|(sequence, change, deadline)| {
            let verified = change.confirm_after_restart(&config, &mut owned, state, deadline);
            match verified {
                Ok(confirmed) => {
                    state.argb().complete(sequence, Ok(confirmed));
                    None
                }
                Err(error) => Some((sequence, error)),
            }
        });
        #[cfg(windows)]
        let monitor = rejected.is_none();
        #[cfg(not(windows))]
        let monitor = true;
        if monitor {
            monitor_owned(
                &config,
                state,
                &mut owned,
                &mut retry,
                MonitorTiming::default(),
                |endpoint, pid| {
                    probe_owned_sdk(endpoint, pid, &|| state.cancel.load(Ordering::SeqCst))
                },
                |cause, pid, generation| {
                    if installed.is_some() {
                        report_ready_change(cause, pid, generation);
                    }
                },
            );
        }
        let exited = owned.shutdown() && owned.job_drained();
        {
            let mut snapshot = state.snapshot.lock().unwrap_or_else(|p| p.into_inner());
            snapshot.ready = false;
            snapshot.populated_inventory_at = None;
            if exited {
                snapshot.backend_pid = None;
            }
        }
        if !exited {
            let error = "Managed OpenRGB exit could not be confirmed; restart blocked";
            #[cfg(windows)]
            state.argb().fail_pending(
                rejected.as_ref().map(|(sequence, _)| *sequence),
                error.into(),
            );
            state.detail(error);
            return false;
        }
        drop(owned);
        #[cfg(windows)]
        if let Some((sequence, error)) = rejected {
            if let Err(recovery) = manual_argb::recover(&config.config_dir) {
                state.argb().fail_pending(Some(sequence), recovery.clone());
                state.detail(recovery);
                return false;
            }
            state.argb().complete(sequence, Err(error));
        }
        #[cfg(windows)]
        {
            let prepared = state.argb().prepared.take();
            if let Some((sequence, change)) = prepared {
                if state.argb_cancelled() {
                    state
                        .argb()
                        .complete(sequence, Err("Managed OpenRGB lease changed".into()));
                } else if let Err(error) = change.publish(&config.config_dir) {
                    if let Err(recovery) = manual_argb::recover(&config.config_dir) {
                        state.argb().fail_pending(Some(sequence), recovery.clone());
                        state.detail(recovery);
                        return false;
                    }
                    state.argb().complete(sequence, Err(error));
                } else {
                    argb = Some((sequence, change, Instant::now() + Duration::from_secs(30)));
                    continue;
                }
            }
        }
        if !state.cancel.load(Ordering::SeqCst) {
            state.wait(retry.delay());
        }
    }
    #[cfg(windows)]
    if argb.is_some()
        && let Err(error) = manual_argb::recover(&config.config_dir)
    {
        state.detail(error);
        return false;
    }
    state.detail("Managed OpenRGB stopped");
    confirmed
}

// Kept injectable only inside this module so the late-detection regression can
// cross the same startup deadline without waiting30real seconds.
struct MonitorTiming {
    startup_limit: Duration,
    health_interval: Duration,
    inventory_interval: Duration,
    poll: Duration,
}
impl Default for MonitorTiming {
    fn default() -> Self {
        Self {
            startup_limit: Duration::from_secs(30),
            health_interval: Duration::from_secs(1),
            inventory_interval: Duration::from_secs(5),
            poll: POLL,
        }
    }
}

impl MonitorTiming {
    fn should_restart(
        &self,
        failure: &ProbeFailure,
        ever_ready: bool,
        ever_populated: bool,
        unhealthy: u32,
        uptime: Duration,
    ) -> bool {
        if matches!(failure, ProbeFailure::Unknown(_)) {
            return false;
        }
        if !ever_ready {
            return uptime >= self.startup_limit;
        }
        // A protocol handshake can precede the hardware scan. Allow one
        // additional startup interval for an owned SDK that stalls on read
        // before reporting any controllers. Anchor it to the child lifetime.
        unhealthy >= 3
            && (!matches!(failure, ProbeFailure::ReadTimeout)
                || ever_populated
                || uptime >= self.startup_limit.saturating_mul(2))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadyCause {
    SdkProbeRecovered,
    InventoryFingerprintChanged,
}

fn report_ready_change(cause: ReadyCause, backend_pid: u32, generation: u64) {
    #[cfg(windows)]
    {
        let cause = match cause {
            ReadyCause::SdkProbeRecovered => "sdk_probe_recovered",
            ReadyCause::InventoryFingerprintChanged => "inventory_fingerprint_changed",
        };
        super::backend_diagnostics::queue_windows_event(
            3,
            format!(
                "event=backend_ready_generation cause={cause} helper_pid={} backend_pid={backend_pid} manager_generation={generation}",
                std::process::id()
            ),
        );
    }
    #[cfg(not(windows))]
    let _ = (cause, backend_pid, generation);
}

fn monitor_owned(
    config: &Config,
    state: &Shared,
    owned: &mut OwnedChild,
    retry: &mut Retry,
    timing: MonitorTiming,
    mut probe: impl FnMut(SocketAddr, u32) -> Result<(), ProbeFailure>,
    mut ready_changed: impl FnMut(ReadyCause, u32, u64),
) {
    let began = Instant::now();
    let mut ready = false;
    let mut ever_ready = false;
    let mut unhealthy = 0;
    let mut inventory = InventoryWatch::default();
    let mut inventory_at = began;
    state
        .snapshot
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .backend_pid = Some(owned.child.id());
    state.detail("Managed OpenRGB child started; waiting for SDK");
    'monitor: while !state.cancel.load(Ordering::SeqCst) {
        match owned.child.try_wait() {
            Ok(None) => {}
            Ok(Some(status)) => {
                state.lifecycle(owned.child.id(), format!("exited: {status}"));
                break;
            }
            Err(e) => {
                state.lifecycle(owned.child.id(), format!("child status failed: {e}"));
                break;
            }
        }
        if let Err(failure) = probe(config.endpoint, owned.child.id()) {
            unhealthy = if matches!(failure, ProbeFailure::Unknown(_)) {
                0
            } else {
                unhealthy + 1
            };
            let reason = match &failure {
                ProbeFailure::Unknown(reason) | ProbeFailure::Confirmed(reason) => reason,
                ProbeFailure::ReadTimeout => "SDK read response",
            };
            {
                let mut snapshot = state.snapshot.lock().unwrap_or_else(|p| p.into_inner());
                snapshot.ready = false;
                snapshot.populated_inventory_at = None;
                snapshot.detail = format!("Managed OpenRGB SDK unavailable: {reason}");
            }
            ready = false;
            if state.restarting.load(Ordering::SeqCst)
                && timing.should_restart(
                    &failure,
                    ever_ready,
                    inventory.ever_populated,
                    unhealthy,
                    began.elapsed(),
                )
            {
                state.lifecycle(owned.child.id(), format!("SDK unhealthy; restarting owned child (failures={unhealthy}, ready_before={ever_ready}, uptime_ms={}, stage={reason})", began.elapsed().as_millis()));
                break;
            }
        } else {
            unhealthy = 0;
            if !ready {
                ready = true;
                let recovered = ever_ready;
                ever_ready = true;
                let generation = {
                    let mut snapshot = state.snapshot.lock().unwrap_or_else(|p| p.into_inner());
                    snapshot.ready = true;
                    snapshot.ready_generation = snapshot.ready_generation.saturating_add(1);
                    snapshot.detail = "Managed OpenRGB SDK ready".into();
                    snapshot.ready_generation
                };
                if recovered {
                    ready_changed(ReadyCause::SdkProbeRecovered, owned.child.id(), generation);
                }
            }
            if Instant::now() >= inventory_at {
                inventory_at = Instant::now() + timing.inventory_interval;
                match scan_inventory(config.endpoint, owned.child.id(), &|| {
                    state.cancel.load(Ordering::SeqCst)
                }) {
                    Ok((count, fingerprint))
                        if !state.cancel.load(Ordering::SeqCst)
                            && listener_owned(config.endpoint, owned.child.id()) =>
                    {
                        if let Some(generation) = inventory.observe(count, fingerprint, state) {
                            ready_changed(
                                ReadyCause::InventoryFingerprintChanged,
                                owned.child.id(),
                                generation,
                            );
                        }
                    }
                    result => {
                        let mut snapshot = state.snapshot.lock().unwrap_or_else(|p| p.into_inner());
                        snapshot.populated_inventory_at = None;
                        if let Err(e) = result
                            && !state.cancel.load(Ordering::SeqCst)
                        {
                            snapshot.detail = format!(
                                "Managed OpenRGB SDK ready; inventory scan unavailable: {e}"
                            );
                        }
                    }
                }
            }
            if began.elapsed() >= Duration::from_secs(60) {
                retry.failures = 0;
            }
            #[cfg(windows)]
            if state.stage_argb(config, owned.child.id()) {
                break;
            }
        }
        let next_health = Instant::now() + timing.health_interval;
        while Instant::now() < next_health {
            if state.cancel.load(Ordering::SeqCst) {
                break;
            }
            match owned.child.try_wait() {
                Ok(None) => {}
                Ok(Some(status)) => {
                    state.lifecycle(owned.child.id(), format!("exited: {status}"));
                    break 'monitor;
                }
                Err(e) => {
                    state.lifecycle(owned.child.id(), format!("child status failed: {e}"));
                    break 'monitor;
                }
            }
            thread::sleep(
                timing
                    .poll
                    .min(next_health.saturating_duration_since(Instant::now())),
            );
        }
    }
}

// Device identity/topology helpers intentionally exclude current colors and mode
// values. SDKIDs remain part of routing; sort away response-list ordering only.
fn fingerprint<'a>(
    controllers: impl IntoIterator<Item = &'a crate::transport::openrgb::ControllerInfo>,
) -> [u8; 32] {
    let mut entries = controllers
        .into_iter()
        .map(|c| {
            (
                c.id,
                crate::devices::openrgb::identity(c),
                crate::devices::openrgb::topology(c),
            )
        })
        .collect::<Vec<_>>();
    entries.sort_unstable();
    Sha256::digest(serde_json::to_vec(&entries).expect("bounded controller fingerprints")).into()
}

fn scan_inventory(
    endpoint: SocketAddr,
    pid: u32,
    cancelled: &impl Fn() -> bool,
) -> Result<(usize, [u8; 32]), String> {
    // One shared deadline bounds connect+scan. Session checks cancellation every
    //10ms, so a slow large inventory never delays owner shutdown to this limit.
    let deadline = Instant::now() + SDK_READ_LIMIT;
    let mut session = crate::transport::openrgb::OpenRgbSession::connect_checked(
        endpoint,
        deadline,
        cancelled,
        |local, peer| check_connected_sdk_owner(endpoint, local, peer, pid),
    )?;
    let inventory = session.scan_inventory(deadline, cancelled)?;
    let controllers = inventory
        .iter()
        .filter_map(|entry| entry.description.as_ref().ok());
    let count = controllers.clone().count();
    // A change in write eligibility must wake exhausted recovery even if
    // all successfully decoded controller descriptions stayed the same.
    let eligible = controllers.filter(|controller| {
        !crate::transport::openrgb::inventory_identity_is_ambiguous(
            &inventory,
            controller.physical_identity(),
        )
    });
    Ok((count, fingerprint(eligible)))
}

struct InventoryWatch {
    last: [u8; 32],
    ever_populated: bool,
}
impl Default for InventoryWatch {
    fn default() -> Self {
        Self {
            last: fingerprint(&[]),
            ever_populated: false,
        }
    }
}
impl InventoryWatch {
    fn observe(&mut self, count: usize, fingerprint: [u8; 32], state: &Shared) -> Option<u64> {
        self.ever_populated |= count > 0;
        let mut snapshot = state.snapshot.lock().unwrap_or_else(|p| p.into_inner());
        snapshot.populated_inventory_at = (count > 0).then(Instant::now);
        let changed = self.last != fingerprint;
        if changed {
            self.last = fingerprint;
            snapshot.ready_generation = snapshot.ready_generation.saturating_add(1);
        }
        snapshot.detail = if count == 0 {
            "Managed OpenRGB SDK ready; waiting for inventory (0 controllers)".into()
        } else {
            format!("Managed OpenRGB SDK ready; inventory {count} controllers")
        };
        changed.then_some(snapshot.ready_generation)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ProbeFailure {
    Unknown(String),
    Confirmed(String),
    ReadTimeout,
}

impl ProbeFailure {
    fn sdk(stage: &str) -> Self {
        Self::Confirmed(format!("SDK {stage}"))
    }
}

fn check_owned_listener(endpoint: SocketAddr, pid: u32, stage: &str) -> Result<(), ProbeFailure> {
    match listener_owner(endpoint) {
        Ok(Some(owner)) if owner == pid => Ok(()),
        Ok(Some(owner)) => Err(ProbeFailure::Confirmed(format!(
            "{stage}: listener belongs to PID {owner}"
        ))),
        Ok(None) => Err(ProbeFailure::Confirmed(format!(
            "{stage}: listener missing"
        ))),
        Err(error) => Err(ProbeFailure::Unknown(format!("{stage}: {error}"))),
    }
}

fn probe_owned_sdk(
    endpoint: SocketAddr,
    pid: u32,
    cancelled: &impl Fn() -> bool,
) -> Result<(), ProbeFailure> {
    if cancelled() {
        return Err(ProbeFailure::Unknown("SDK probe cancelled".into()));
    }
    check_owned_listener(endpoint, pid, "ownership before SDK probe")?;
    let result = probe_sdk(endpoint, cancelled, |stream| {
        let owned = || {
            let local = stream.local_addr().map_err(|error| error.to_string())?;
            let peer = stream.peer_addr().map_err(|error| error.to_string())?;
            check_connected_sdk_owner(endpoint, local, peer, pid)
        };
        owned().map_err(|error| ProbeFailure::Unknown(format!("ownership of SDK probe: {error}")))
    });
    if cancelled() {
        return Err(ProbeFailure::Unknown("SDK probe cancelled".into()));
    }
    check_owned_listener(endpoint, pid, "ownership after SDK probe")?;
    result
}

// Same protocol6 negotiation as vendor/openrgb2/src/protocol/{mod,stream}.rs.
// Its internal framing helpers are private; this probe sends only packet40 and
// accepts exactly20bytes, without enumeration, client flags or device writes.
fn probe_sdk(
    endpoint: SocketAddr,
    cancelled: &impl Fn() -> bool,
    check: impl FnOnce(&TcpStream) -> Result<(), ProbeFailure>,
) -> Result<(), ProbeFailure> {
    let mut stream = TcpStream::connect_timeout(&endpoint, IO_LIMIT)
        .map_err(|_| ProbeFailure::sdk("connect"))?;
    check(&stream)?;
    if cancelled() {
        return Err(ProbeFailure::Unknown("SDK probe cancelled".into()));
    }
    if stream.set_write_timeout(Some(IO_LIMIT)).is_err() {
        return Err(ProbeFailure::sdk("configure timeouts"));
    }
    let mut request = [0u8; 20];
    request[..4].copy_from_slice(b"ORGB");
    request[8..12].copy_from_slice(&40u32.to_le_bytes());
    request[12..16].copy_from_slice(&4u32.to_le_bytes());
    request[16..].copy_from_slice(&6u32.to_le_bytes());
    if stream.write_all(&request).is_err() {
        return Err(ProbeFailure::sdk("write request"));
    }
    // A timed-out blocking receive can leave a Winsock connection indeterminate.
    // Poll a nonblocking socket so cancellation and partial replies share one deadline.
    stream
        .set_nonblocking(true)
        .map_err(|_| ProbeFailure::sdk("configure response socket"))?;
    let mut response = [0u8; 20];
    let deadline = Instant::now() + SDK_READ_LIMIT;
    let mut offset = 0;
    while offset < response.len() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if cancelled() {
            return Err(ProbeFailure::Unknown("SDK probe cancelled".into()));
        }
        if remaining.is_zero() {
            return Err(ProbeFailure::ReadTimeout);
        }
        match stream.read(&mut response[offset..]) {
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(remaining.min(POLL));
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Ok(0) | Err(_) => return Err(ProbeFailure::sdk("read response")),
            Ok(n) => offset += n,
        }
    }
    if response[..16] != request[..16] || u32::from_le_bytes(response[16..].try_into().unwrap()) < 6
    {
        return Err(ProbeFailure::sdk("validate response"));
    }
    Ok(())
}

pub(super) fn sdk_endpoint_owner(
    endpoint: SocketAddr,
    socket: Option<(SocketAddr, SocketAddr)>,
) -> Result<Option<u32>, String> {
    let Some((local, peer)) = socket else {
        return listener_owner(endpoint);
    };
    // Like the listener check, select the configured loopback IP and port.
    // The TCP row below compares the actual socket's IPv6 scope IDs as well.
    if peer.ip() != endpoint.ip() || peer.port() != endpoint.port() {
        return Err("Managed OpenRGB connected to an unexpected endpoint".into());
    }
    connected_peer_owner(local, peer)
}

fn check_connected_sdk_owner(
    endpoint: SocketAddr,
    local: SocketAddr,
    peer: SocketAddr,
    pid: u32,
) -> Result<(), String> {
    if sdk_endpoint_owner(endpoint, Some((local, peer)))? != Some(pid) {
        return Err("OpenRGB connection is not owned by the expected backend child".into());
    }
    Ok(())
}

// Ownership must be established independently of the SDK response. This also
// closes the bind-to-spawn race: a foreign listener can never make us ready.
#[cfg(windows)]
pub fn listener_owner(endpoint: SocketAddr) -> Result<Option<u32>, String> {
    query_listener(endpoint, false)
}

// Retry needs a free endpoint. A wildcard listener is a conflict, never
// evidence that an OpenRGB child owns the exact address.
#[cfg(windows)]
pub(super) fn reserve_listener_conflict(endpoint: SocketAddr) -> Result<Option<u32>, String> {
    reserve_listener_conflict_with(endpoint, query_listener)
}

#[cfg(windows)]
fn reserve_listener_conflict_with(
    endpoint: SocketAddr,
    mut query: impl FnMut(SocketAddr, bool) -> Result<Option<u32>, String>,
) -> Result<Option<u32>, String> {
    let conflict = query(endpoint, true)?;
    if let (None, SocketAddr::V4(v4)) = (conflict, endpoint) {
        // The IPv6 table does not expose IPV6_V6ONLY. Treat a same-port
        // IPv6 wildcard conservatively when retrying an IPv4 listener.
        let mapped = SocketAddr::new(v4.ip().to_ipv6_mapped().into(), v4.port());
        return query(mapped, true);
    }
    Ok(conflict)
}

#[cfg(not(windows))]
pub(super) fn reserve_listener_conflict(_: SocketAddr) -> Result<Option<u32>, String> {
    Err("Listener ownership requires Windows".into())
}

#[cfg(windows)]
fn query_listener(endpoint: SocketAddr, accept_wildcard: bool) -> Result<Option<u32>, String> {
    const TCP_TABLE_OWNER_PID_LISTENER: u32 = 3;
    read_listener_owner(endpoint, accept_wildcard, |buffer, size| {
        query_tcp_owner_table(endpoint, TCP_TABLE_OWNER_PID_LISTENER, buffer, size)
    })
}

#[cfg(windows)]
pub(super) fn connected_peer_owner(
    local: SocketAddr,
    peer: SocketAddr,
) -> Result<Option<u32>, String> {
    const TCP_TABLE_OWNER_PID_CONNECTIONS: u32 = 4;
    validate_connected_endpoints(local, peer)?;
    read_tcp_owner_table(
        "connected TCP",
        |buffer, size| query_tcp_owner_table(peer, TCP_TABLE_OWNER_PID_CONNECTIONS, buffer, size),
        |bytes| parse_connected_peer_owner(local, peer, bytes),
    )
}

#[cfg(windows)]
fn query_tcp_owner_table(
    endpoint: SocketAddr,
    class: u32,
    buffer: &mut [u32],
    size: &mut u32,
) -> u32 {
    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn GetExtendedTcpTable(
            table: *mut std::ffi::c_void,
            size: *mut u32,
            order: i32,
            family: u32,
            class: u32,
            reserved: u32,
        ) -> u32;
    }
    let family = if endpoint.is_ipv4() { 2 } else { 23 };
    let table = if buffer.is_empty() {
        std::ptr::null_mut()
    } else {
        buffer.as_mut_ptr().cast()
    };
    // The caller provides aligned storage and initializes size to its available byte length.
    unsafe { GetExtendedTcpTable(table, size, 0, family, class, 0) }
}

#[cfg(windows)]
fn read_listener_owner(
    endpoint: SocketAddr,
    accept_wildcard: bool,
    read_table: impl FnMut(&mut [u32], &mut u32) -> u32,
) -> Result<Option<u32>, String> {
    read_tcp_owner_table("listener", read_table, |bytes| {
        parse_listener_owner(endpoint, accept_wildcard, bytes)
    })
}

#[cfg(windows)]
fn read_tcp_owner_table(
    description: &str,
    mut read_table: impl FnMut(&mut [u32], &mut u32) -> u32,
    parse_table: impl FnOnce(&[u8]) -> Result<Option<u32>, String>,
) -> Result<Option<u32>, String> {
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};

    const MAX_TABLE_SIZE: u32 = 4 * 1024 * 1024;
    const MAX_READS: usize = 3;
    let mut size = 0;
    let status = read_table(&mut [], &mut size);
    if status != ERROR_INSUFFICIENT_BUFFER {
        return Err(format!(
            "OpenRGB {description} table sizing failed (Win32 {status})"
        ));
    }
    for _ in 0..MAX_READS {
        if !(4..=MAX_TABLE_SIZE).contains(&size) {
            return Err(format!(
                "Invalid OpenRGB {description} table size ({size} bytes)"
            ));
        }
        let capacity = size;
        let mut aligned = vec![0u32; (capacity as usize).div_ceil(4)];
        match read_table(&mut aligned, &mut size) {
            NO_ERROR => {
                if !(4..=capacity).contains(&size) {
                    return Err(format!(
                        "Invalid OpenRGB {description} table result size ({size} bytes)"
                    ));
                }
                // Every byte is initialized and the returned length fits the allocation.
                let bytes = unsafe {
                    std::slice::from_raw_parts(aligned.as_ptr().cast::<u8>(), size as usize)
                };
                return parse_table(bytes);
            }
            ERROR_INSUFFICIENT_BUFFER if size > capacity && size <= MAX_TABLE_SIZE => {}
            ERROR_INSUFFICIENT_BUFFER => {
                return Err(format!(
                    "Invalid OpenRGB {description} table resize ({capacity} to {size} bytes)"
                ));
            }
            status => {
                return Err(format!(
                    "OpenRGB {description} table read failed (Win32 {status})"
                ));
            }
        }
    }
    Err(format!(
        "OpenRGB {description} table kept growing during reads"
    ))
}

#[cfg(any(windows, test))]
fn validate_connected_endpoints(local: SocketAddr, peer: SocketAddr) -> Result<(), String> {
    let is_native_loopback =
        |address: SocketAddr| address.ip().is_loopback() && address.port() != 0;
    if local == peer
        || local.is_ipv4() != peer.is_ipv4()
        || !is_native_loopback(local)
        || !is_native_loopback(peer)
    {
        return Err(
            "OpenRGB connected ownership requires distinct native loopback endpoints".into(),
        );
    }
    Ok(())
}

#[cfg(any(windows, test))]
fn parse_connected_peer_owner(
    local: SocketAddr,
    peer: SocketAddr,
    bytes: &[u8],
) -> Result<Option<u32>, String> {
    const MIB_TCP_STATE_ESTAB: u32 = 5;
    let Some(count) = bytes.get(..4) else {
        return Err("Invalid OpenRGB connected TCP ownership table".into());
    };
    let count = u32::from_ne_bytes(count.try_into().unwrap()) as usize;
    // MIB_TCPROW_OWNER_PID and MIB_TCP6ROW_OWNER_PID use distinct layouts.
    let (stride, state_offset, pid_offset) = if peer.is_ipv4() {
        (24, 0, 20)
    } else {
        (56, 48, 52)
    };
    if count > (bytes.len() - 4) / stride {
        return Err("Truncated OpenRGB connected TCP ownership table".into());
    }

    let mut owner = None;
    for row in bytes[4..].chunks_exact(stride).take(count) {
        let state = u32::from_ne_bytes(row[state_offset..state_offset + 4].try_into().unwrap());
        if state != MIB_TCP_STATE_ESTAB {
            continue;
        }

        // Match the server's row, whose local and remote addresses are reversed from our socket.
        let matches = match (peer, local) {
            (SocketAddr::V4(server), SocketAddr::V4(client)) => {
                row[4..8] == server.ip().octets()
                    && row[8..10] == server.port().to_be_bytes()
                    && row[12..16] == client.ip().octets()
                    && row[16..18] == client.port().to_be_bytes()
            }
            (SocketAddr::V6(server), SocketAddr::V6(client)) => {
                row[..16] == server.ip().octets()
                    && row[16..20] == server.scope_id().to_be_bytes()
                    && row[20..22] == server.port().to_be_bytes()
                    && row[24..40] == client.ip().octets()
                    && row[40..44] == client.scope_id().to_be_bytes()
                    && row[44..46] == client.port().to_be_bytes()
            }
            _ => return Err("Mismatched OpenRGB connected TCP address families".into()),
        };
        if matches {
            let pid = u32::from_ne_bytes(row[pid_offset..pid_offset + 4].try_into().unwrap());
            if pid == 0 || owner.replace(pid).is_some() {
                return Err("Ambiguous OpenRGB connected TCP owner".into());
            }
        }
    }
    Ok(owner)
}

#[cfg(windows)]
fn parse_listener_owner(
    endpoint: SocketAddr,
    accept_wildcard: bool,
    bytes: &[u8],
) -> Result<Option<u32>, String> {
    let Some(count) = bytes.get(..4) else {
        return Err("Invalid OpenRGB listener ownership table".into());
    };
    let count = u32::from_ne_bytes(count.try_into().unwrap()) as usize;
    let stride = if endpoint.is_ipv4() { 24 } else { 56 };
    if count > bytes.len().saturating_sub(4) / stride {
        return Err("Truncated OpenRGB listener ownership table".into());
    }
    Ok((0..count).find_map(|i| {
        let row = &bytes[4 + i * stride..4 + (i + 1) * stride];
        let (address, port_offset, pid_offset): (std::net::IpAddr, usize, usize) =
            if endpoint.is_ipv4() {
                (
                    std::net::Ipv4Addr::from(<[u8; 4]>::try_from(&row[4..8]).unwrap()).into(),
                    8,
                    20,
                )
            } else {
                (
                    std::net::Ipv6Addr::from(<[u8; 16]>::try_from(&row[..16]).unwrap()).into(),
                    20,
                    52,
                )
            };
        let wildcard = accept_wildcard
            && (address.is_unspecified()
                || (endpoint.ip().to_canonical().is_ipv4()
                    && address.to_canonical().is_unspecified()));
        let matches = (address == endpoint.ip() || wildcard)
            && u16::from_be_bytes(row[port_offset..port_offset + 2].try_into().unwrap())
                == endpoint.port();
        matches.then(|| u32::from_ne_bytes(row[pid_offset..pid_offset + 4].try_into().unwrap()))
    }))
}

#[cfg(not(windows))]
pub fn listener_owner(_: SocketAddr) -> Result<Option<u32>, String> {
    Err("Listener ownership requires Windows".into())
}

fn listener_owned(endpoint: SocketAddr, pid: u32) -> bool {
    listener_owner(endpoint).ok().flatten() == Some(pid)
}

#[cfg(all(test, windows))]
#[path = "managed_backend/inventory_tests.rs"]
mod inventory_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_is_bounded_and_limits_six_starts_per_ten_minutes() {
        let mut retry = Retry::default();
        assert_eq!(
            (0..9).map(|_| retry.delay().as_secs()).collect::<Vec<_>>(),
            [1, 2, 5, 15, 30, 60, 60, 60, 60]
        );
        let now = Instant::now();
        for _ in 0..6 {
            assert!(retry.permitted(now));
            retry.starts.push_back(now);
        }
        assert!(!retry.permitted(now + Duration::from_secs(599)));
        assert!(retry.permitted(now + Duration::from_secs(600)));
    }

    #[test]
    fn command_has_only_headless_arguments() {
        let config = fixture();
        let command = command(&config);
        assert_eq!(
            command
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            [
                "--server",
                "--server-host",
                "127.0.0.1",
                "--server-port",
                "6742",
                "--noautoconnect",
                "--config",
                config.config_dir.to_str().unwrap()
            ]
        );
        #[cfg(windows)]
        assert!(command.get_envs().any(|(key, value)| {
            key == "APPDATA" && value == Some(config.config_dir.as_os_str())
        }));
    }

    #[test]
    fn installed_command_sets_lighting_only_and_protected_runtime_environment() {
        let config = fixture();
        let launch = InstalledLaunch {
            windows: PathBuf::from("windows"),
            system: PathBuf::from("system"),
            outbox: PathBuf::from("outbox"),
        };
        let mut command = command(&config);
        installed_command(&mut command, &config, &launch);
        assert_eq!(command.get_args().last().unwrap(), "--lighting-only");
        assert_eq!(command.get_current_dir(), config.executable.parent());
        let env: std::collections::BTreeMap<_, _> = command.get_envs().collect();
        for key in ["APPDATA", "LOCALAPPDATA", "USERPROFILE", "TEMP", "TMP"] {
            assert_eq!(
                env[std::ffi::OsStr::new(key)],
                Some(config.config_dir.as_os_str())
            );
        }
        assert_eq!(
            env[std::ffi::OsStr::new("PATH")],
            Some(launch.system.as_os_str())
        );
        assert_eq!(env.len(), 9);
    }

    #[test]
    fn authorized_identity_rejects_changed_path_or_hash() {
        let config = fixture();
        assert!(
            config
                .require_identity(
                    &config.executable,
                    &config.expected_executable_sha256.to_uppercase()
                )
                .is_ok()
        );
        assert!(
            config
                .require_identity(&config.executable, &"b".repeat(64))
                .is_err()
        );
        assert!(
            config
                .require_identity(&config.config_dir, &config.expected_executable_sha256)
                .is_err()
        );
    }

    #[test]
    #[cfg(windows)]
    fn direct_guard_checks_pid_readiness_and_owner_drop() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let state = Arc::new(Shared {
            snapshot: Mutex::new(Snapshot {
                ready: true,
                backend_pid: Some(std::process::id()),
                ..Snapshot::default()
            }),
            cancel: AtomicBool::new(false),
            restarting: AtomicBool::new(true),
            wake: Condvar::new(),
            gate: Mutex::new(()),
            #[cfg(windows)]
            argb: Mutex::default(),
        });
        let manager = Manager {
            shared: state.clone(),
            worker: None,
            endpoint: listener.local_addr().unwrap(),
            installed: false,
            _ownership_lock: None,
        };
        let guard = manager.guard();
        assert!(guard(None).is_ok());
        state.snapshot.lock().unwrap().backend_pid = Some(std::process::id().wrapping_add(1));
        assert!(guard(None).is_err());
        state.snapshot.lock().unwrap().backend_pid = Some(std::process::id());
        state.snapshot.lock().unwrap().ready = false;
        assert!(guard(None).is_err());
        state.snapshot.lock().unwrap().ready = true;
        assert!(guard(None).is_ok());
        drop(manager);
        assert!(guard(None).is_err());
    }

    fn fixture() -> Config {
        Config {
            version: 1,
            enabled: true,
            executable: std::env::current_exe().unwrap(),
            config_dir: std::env::temp_dir(),
            endpoint: "127.0.0.1:6742".parse().unwrap(),
            expected_executable_sha256: "a".repeat(64),
            graceful_shutdown: false,
        }
    }

    #[test]
    fn explicit_config_rejects_unknown_missing_fields_remote_endpoint_and_bad_pin() {
        assert!(serde_json::from_str::<Config>(r#"{"enabled":true}"#).is_err());
        let mut value = serde_json::json!({"version":1,"enabled":true,"executable":"a","config_dir":"b","endpoint":"127.0.0.1:6742","expected_executable_sha256":"a".repeat(64)});
        value["unknown"] = true.into();
        assert!(serde_json::from_value::<Config>(value).is_err());
        let mut config = fixture();
        config.endpoint = "192.0.2.1:6742".parse().unwrap();
        assert!(config.validate().is_err());
        config = fixture();
        config.expected_executable_sha256 = "z".repeat(64);
        assert!(config.validate().is_err());
    }

    #[test]
    fn graceful_shutdown_is_explicit_and_does_not_leak_inherited_opt_in() {
        let mut value = serde_json::json!({"version":1,"enabled":true,"executable":"a","config_dir":"b","endpoint":"127.0.0.1:6742","expected_executable_sha256":"a".repeat(64)});
        let legacy: Config = serde_json::from_value(value.clone()).unwrap();
        assert!(!legacy.graceful_shutdown);
        assert!(
            command(&legacy)
                .get_envs()
                .any(|(key, value)| { key == "PRISMESTRA_PARENT_PIPE" && value.is_none() })
        );
        value["graceful_shutdown"] = true.into();
        let enabled: Config = serde_json::from_value(value.clone()).unwrap();
        assert!(enabled.graceful_shutdown);
        assert!(command(&enabled).get_envs().any(|(key, value)| {
            key == "PRISMESTRA_PARENT_PIPE" && value == Some(std::ffi::OsStr::new("1"))
        }));
        value["graceful_shutdown"] = "true".into();
        assert!(serde_json::from_value::<Config>(value).is_err());
    }

    #[test]
    fn cold_inventory_read_timeout_uses_only_the_bounded_startup_grace() {
        let timing = MonitorTiming::default();
        let read = ProbeFailure::ReadTimeout;
        let hard = ProbeFailure::Confirmed("listener missing".into());
        let unknown = ProbeFailure::Unknown("ownership table unreadable".into());

        assert!(!timing.should_restart(&read, true, false, 3, Duration::from_millis(11_110)));
        assert!(!timing.should_restart(&read, true, false, 9, Duration::from_millis(35_966)));
        assert!(!timing.should_restart(&read, true, false, 9, Duration::from_millis(59_999)));
        assert!(timing.should_restart(&read, true, false, 9, Duration::from_secs(60)));
        assert!(timing.should_restart(&read, true, true, 3, Duration::from_millis(11_110)));
        assert!(timing.should_restart(&hard, true, false, 3, Duration::from_millis(11_110)));
        assert!(!timing.should_restart(&unknown, true, false, 9, Duration::from_secs(120)));
        assert!(timing.should_restart(&read, false, false, 9, Duration::from_secs(30)));
    }

    #[test]
    fn loopback_probe_checks_the_connected_socket_before_writing() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            assert_eq!(stream.read(&mut [0]).unwrap(), 0);
        });
        let result = probe_sdk(endpoint, &|| false, |stream| {
            assert_eq!(stream.peer_addr().unwrap(), endpoint);
            Err(ProbeFailure::Unknown(
                "Fixture refused the connected socket".into(),
            ))
        });
        assert_eq!(
            result,
            Err(ProbeFailure::Unknown(
                "Fixture refused the connected socket".into()
            ))
        );
        server.join().unwrap();
    }

    #[test]
    fn loopback_probe_requires_exact_sdk_header_and_protocol() {
        for valid in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(1)))
                    .unwrap();
                let mut request = [0; 20];
                stream.read_exact(&mut request).unwrap();
                assert_eq!(&request[..4], b"ORGB");
                assert_eq!(u32::from_le_bytes(request[8..12].try_into().unwrap()), 40);
                if !valid {
                    request[12] = 255;
                }
                stream.write_all(&request).unwrap();
            });
            assert_eq!(
                probe_sdk(address, &|| false, |_| Ok(())),
                if valid {
                    Ok(())
                } else {
                    Err(ProbeFailure::sdk("validate response"))
                }
            );
            server.join().unwrap();
        }
    }

    #[test]
    #[cfg(windows)]
    fn late_sdk_reply_keeps_ready_owner_until_responses_stop() {
        let image = std::env::current_exe().unwrap();
        let mut command = Command::new(&image);
        command
            .args([
                "--exact",
                "app::managed_backend::tests::fake_child_wait",
                "--ignored",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut owned = spawn_owned(&mut command, regular_file(&image).unwrap()).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut config = fixture();
        config.endpoint = listener.local_addr().unwrap();
        let mut frame_client = TcpStream::connect(config.endpoint).unwrap();
        let (mut frame_receiver, _) = listener.accept().unwrap();
        let server_listener = listener.try_clone().unwrap();
        let server = thread::spawn(move || {
            let mut stalled = Vec::new();
            for attempt in 0..7 {
                let (mut stream, _) = server_listener.accept().unwrap();
                let mut request = [0; 20];
                stream.read_exact(&mut request).unwrap();
                assert_eq!(&request[..4], b"ORGB");
                match attempt {
                    0 => {
                        stream.write_all(&request).unwrap();
                        // Health checks use this fixture's listener PID. Inventory
                        // still verifies the separate managed child PID and closes
                        // the connection before sending any SDK bytes.
                        let (mut inventory, _) = server_listener.accept().unwrap();
                        inventory
                            .set_read_timeout(Some(SDK_READ_LIMIT + IO_LIMIT))
                            .unwrap();
                        assert_eq!(inventory.read(&mut [0]).unwrap(), 0);
                    }
                    1..=3 => {
                        thread::sleep(IO_LIMIT + Duration::from_millis(50));
                        // The independent stream is still receiving frames while
                        // this client waits on its service response.
                        let mut frame = [0; 26];
                        frame[..4].copy_from_slice(b"ORGB");
                        frame[8..12].copy_from_slice(&1050u32.to_le_bytes());
                        frame[12..16].copy_from_slice(&10u32.to_le_bytes());
                        frame[16..20].copy_from_slice(&10u32.to_le_bytes());
                        frame[20..22].copy_from_slice(&1u16.to_le_bytes());
                        frame[22] = attempt;
                        frame_client.write_all(&frame).unwrap();
                        let mut received = [0; 26];
                        frame_receiver.read_exact(&mut received).unwrap();
                        assert_eq!(received, frame);
                        stream.write_all(&request).unwrap();
                    }
                    _ => stalled.push(stream), // Open, but sends no SDK response.
                }
            }
            // Hold the final unanswered connection through its real read budget.
            stalled
                .last_mut()
                .unwrap()
                .set_read_timeout(Some(SDK_READ_LIMIT + IO_LIMIT))
                .unwrap();
            assert_eq!(stalled.last_mut().unwrap().read(&mut [0]).unwrap(), 0);
        });

        let state = Shared {
            snapshot: Mutex::new(Snapshot::default()),
            cancel: AtomicBool::new(false),
            restarting: AtomicBool::new(true),
            wake: Condvar::new(),
            gate: Mutex::new(()),
            #[cfg(windows)]
            argb: Mutex::default(),
        };
        let mut probes = 0;
        // The socket fixture runs inside the test process. The managed child
        // fixture lets the actual monitor observe process lifetime separately.
        monitor_owned(
            &config,
            &state,
            &mut owned,
            &mut Retry::default(),
            MonitorTiming {
                startup_limit: Duration::ZERO, // Exercise the post-startup watchdog.
                health_interval: Duration::ZERO,
                inventory_interval: Duration::from_secs(60),
                ..MonitorTiming::default()
            },
            |endpoint, _| {
                probes += 1;
                assert!(probes <= 7, "the monitor did not restart a stalled SDK");
                if (2..=5).contains(&probes) {
                    let snapshot = state.snapshot.lock().unwrap();
                    assert!(snapshot.ready);
                    assert_eq!(snapshot.ready_generation, 1);
                }
                probe_owned_sdk(endpoint, std::process::id(), &|| false)
            },
            |_, _, _| panic!("the initial Ready and an unrecovered failure are not changes"),
        );
        server.join().unwrap();
        assert_eq!(probes, 7);
        let snapshot = state.snapshot.lock().unwrap();
        assert!(!snapshot.ready);
        assert_eq!(snapshot.ready_generation, 1);
        assert!(snapshot.detail.contains("restarting owned child"));
        assert!(snapshot.detail.contains("stage=SDK read response"));
    }

    #[test]
    #[cfg(windows)]
    fn listener_ownership_rejects_other_pid_for_both_loopback_families() {
        for bind in ["127.0.0.1:0", "[::1]:0"] {
            let listener = TcpListener::bind(bind).unwrap();
            let address = listener.local_addr().unwrap();
            assert!(listener_owned(address, std::process::id()));
            assert!(!listener_owned(address, std::process::id().wrapping_add(1)));
        }
    }

    #[test]
    #[cfg(windows)]
    fn reserve_detects_wildcards_without_claiming_exact_ownership() {
        fn table_for(address: SocketAddr) -> Vec<u8> {
            let mut table = vec![0u8; if address.is_ipv4() { 28 } else { 60 }];
            table[..4].copy_from_slice(&1u32.to_ne_bytes());
            let (port, pid) = match address.ip() {
                std::net::IpAddr::V4(ip) => {
                    table[8..12].copy_from_slice(&ip.octets());
                    (12, 24)
                }
                std::net::IpAddr::V6(ip) => {
                    table[4..20].copy_from_slice(&ip.octets());
                    (24, 56)
                }
            };
            table[port..port + 2].copy_from_slice(&address.port().to_be_bytes());
            table[pid..pid + 4].copy_from_slice(&42u32.to_ne_bytes());
            table
        }

        for (endpoint, wildcard) in [
            ("127.0.0.1:6742", "0.0.0.0:6742"),
            ("[::1]:6742", "[::]:6742"),
        ] {
            let endpoint = endpoint.parse().unwrap();
            let mut wildcard: SocketAddr = wildcard.parse().unwrap();
            assert_eq!(
                parse_listener_owner(endpoint, false, &table_for(wildcard)),
                Ok(None)
            );
            assert_eq!(
                parse_listener_owner(endpoint, true, &table_for(wildcard)),
                Ok(Some(42))
            );
            wildcard.set_port(6743);
            assert_eq!(
                parse_listener_owner(endpoint, true, &table_for(wildcard)),
                Ok(None)
            );
            assert_eq!(
                parse_listener_owner(endpoint, false, &table_for(endpoint)),
                Ok(Some(42))
            );
        }
        let endpoint = "127.0.0.1:6742".parse().unwrap();
        let unrelated = table_for("192.0.2.1:6742".parse().unwrap());
        assert_eq!(parse_listener_owner(endpoint, true, &unrelated), Ok(None));
        for address in [
            "[::]:6742",
            "[::ffff:0.0.0.0]:6742",
            "[::ffff:127.0.0.1]:6742",
        ] {
            let ipv6 = table_for(address.parse().unwrap());
            assert_eq!(
                reserve_listener_conflict_with(endpoint, |target, wildcard| {
                    if target.is_ipv4() {
                        return Ok(None);
                    }
                    parse_listener_owner(target, wildcard, &ipv6)
                }),
                Ok(Some(42))
            );
        }
        assert!(
            reserve_listener_conflict_with(endpoint, |target, _| {
                if target.is_ipv4() {
                    Ok(None)
                } else {
                    Err("IPv6 table unavailable".into())
                }
            })
            .is_err()
        );
    }

    #[test]
    fn connected_peer_owner_matches_only_the_established_server_tuple() {
        fn row(local: SocketAddr, remote: SocketAddr, state: u32, pid: u32) -> Vec<u8> {
            let mut row = Vec::new();
            let endpoint = |row: &mut Vec<u8>, address: SocketAddr| {
                match address {
                    SocketAddr::V4(address) => row.extend(address.ip().octets()),
                    SocketAddr::V6(address) => {
                        row.extend(address.ip().octets());
                        row.extend(address.scope_id().to_be_bytes());
                    }
                }
                row.extend(address.port().to_be_bytes());
                // Windows does not define the high 16 bits of its port DWORDs.
                row.extend([0x12, 0x34]);
            };
            if local.is_ipv4() {
                row.extend(state.to_ne_bytes());
            }
            endpoint(&mut row, local);
            endpoint(&mut row, remote);
            if local.is_ipv6() {
                row.extend(state.to_ne_bytes());
            }
            row.extend(pid.to_ne_bytes());
            row
        }

        fn table(rows: &[Vec<u8>]) -> Vec<u8> {
            let mut bytes = (rows.len() as u32).to_ne_bytes().to_vec();
            bytes.extend(rows.iter().flatten());
            bytes
        }

        for (local, peer, wrong_address) in [
            ("127.0.0.2:50123", "127.0.0.1:6742", "127.0.0.1:50123"),
            ("[::1]:50123", "[::1]:6742", "[::1%2]:50123"),
            ("[::1%2]:50123", "[::1%2]:6742", "[::1]:50123"),
        ] {
            let local: SocketAddr = local.parse().unwrap();
            let peer: SocketAddr = peer.parse().unwrap();
            validate_connected_endpoints(local, peer).unwrap();
            let mut wrong_port = local;
            wrong_port.set_port(local.port() + 1);
            let mut rows = vec![
                row(local, peer, 5, 1),
                row(peer, wrong_port, 5, 2),
                row(peer, wrong_address.parse().unwrap(), 5, 3),
                row(peer, local, 8, 4),
            ];
            assert_eq!(
                parse_connected_peer_owner(local, peer, &table(&rows)),
                Ok(None)
            );

            rows.push(row(peer, local, 5, 42));
            let bytes = table(&rows);
            assert_eq!(
                parse_connected_peer_owner(local, peer, &bytes),
                Ok(Some(42))
            );
            assert!(parse_connected_peer_owner(local, peer, &bytes[..bytes.len() - 1]).is_err());

            rows.push(row(peer, local, 5, 42));
            assert!(parse_connected_peer_owner(local, peer, &table(&rows)).is_err());
            assert!(
                parse_connected_peer_owner(local, peer, &table(&[row(peer, local, 5, 0)])).is_err()
            );
        }
    }

    #[test]
    fn connected_peer_owner_rejects_unrepresentable_endpoints() {
        for (local, peer) in [
            ("127.0.0.1:6742", "127.0.0.1:6742"),
            ("127.0.0.1:50123", "[::1]:6742"),
            ("127.0.0.1:50123", "127.0.0.1:0"),
            ("127.0.0.1:50123", "192.0.2.1:6742"),
            ("[::ffff:127.0.0.1]:50123", "[::ffff:127.0.0.1]:6742"),
        ] {
            assert!(
                validate_connected_endpoints(local.parse().unwrap(), peer.parse().unwrap())
                    .is_err()
            );
        }
    }

    #[test]
    #[cfg(windows)]
    fn connected_peer_owner_observes_an_accepted_loopback_socket() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        assert_eq!(
            connected_peer_owner(client.local_addr().unwrap(), client.peer_addr().unwrap()),
            Ok(Some(std::process::id()))
        );
        drop(server);
    }

    #[test]
    #[cfg(windows)]
    fn listener_table_retries_growth_and_checks_the_returned_size() {
        use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};

        let endpoint = "127.0.0.1:6742".parse().unwrap();
        let mut calls = 0;
        let owner = read_listener_owner(endpoint, false, |buffer, size| {
            calls += 1;
            match calls {
                1 => {
                    assert!(buffer.is_empty());
                    *size = 4;
                    ERROR_INSUFFICIENT_BUFFER
                }
                2 => {
                    assert_eq!((*size, buffer.len()), (4, 1));
                    *size = 28;
                    ERROR_INSUFFICIENT_BUFFER
                }
                3 => {
                    assert_eq!((*size, buffer.len()), (28, 7));
                    buffer[0] = 1;
                    buffer[2] = u32::from_ne_bytes([127, 0, 0, 1]);
                    let [port_hi, port_lo] = 6742u16.to_be_bytes();
                    buffer[3] = u32::from_ne_bytes([port_hi, port_lo, 0, 0]);
                    buffer[6] = 4321;
                    NO_ERROR
                }
                _ => panic!("read continued after success"),
            }
        });
        assert_eq!(owner, Ok(Some(4321)));

        for (status, size) in [
            (NO_ERROR, 3),
            (NO_ERROR, 5),
            (ERROR_INSUFFICIENT_BUFFER, 4),
            (ERROR_INSUFFICIENT_BUFFER, 4 * 1024 * 1024 + 1),
            (5, 4),
        ] {
            let mut reads = 0;
            let result = read_listener_owner(endpoint, false, |buffer, returned| {
                if buffer.is_empty() {
                    *returned = 4;
                    return ERROR_INSUFFICIENT_BUFFER;
                }
                reads += 1;
                *returned = size;
                status
            });
            assert!(result.is_err());
            assert_eq!(reads, 1);
        }

        let mut reads = 0;
        let result = read_listener_owner(endpoint, false, |buffer, size| {
            reads += usize::from(!buffer.is_empty());
            *size += 4;
            ERROR_INSUFFICIENT_BUFFER
        });
        assert!(result.is_err());
        assert_eq!(reads, 3);
    }

    #[test]
    #[cfg(windows)]
    fn unknown_ownership_revokes_readiness_without_triggering_restart() {
        let image = std::env::current_exe().unwrap();
        let mut command = Command::new(&image);
        command
            .args([
                "--exact",
                "app::managed_backend::tests::fake_child_wait",
                "--ignored",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut owned = spawn_owned(&mut command, regular_file(&image).unwrap()).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut config = fixture();
        config.endpoint = listener.local_addr().unwrap();
        let state = Shared {
            snapshot: Mutex::new(Snapshot::default()),
            cancel: AtomicBool::new(false),
            restarting: AtomicBool::new(true),
            wake: Condvar::new(),
            gate: Mutex::new(()),
            #[cfg(windows)]
            argb: Mutex::default(),
        };
        let mut probes = 0;
        let mut changes = Vec::new();
        let pid = owned.child.id();
        monitor_owned(
            &config,
            &state,
            &mut owned,
            &mut Retry::default(),
            MonitorTiming {
                startup_limit: Duration::ZERO,
                health_interval: Duration::ZERO,
                ..MonitorTiming::default()
            },
            |_, _| {
                probes += 1;
                let snapshot = state.snapshot.lock().unwrap();
                match probes {
                    1..=3 | 10 => Err(ProbeFailure::Unknown("ownership table unreadable".into())),
                    4 => {
                        assert!(!snapshot.ready);
                        assert!(snapshot.detail.contains("ownership table unreadable"));
                        Ok(())
                    }
                    5 => {
                        assert!(snapshot.ready);
                        Err(ProbeFailure::Confirmed("listener missing".into()))
                    }
                    7 => {
                        assert!(!snapshot.ready);
                        Ok(())
                    }
                    6 | 9 | 11..=13 => {
                        assert!(!snapshot.ready);
                        Err(ProbeFailure::Confirmed("listener missing".into()))
                    }
                    8 => {
                        assert!(snapshot.ready);
                        Err(ProbeFailure::Confirmed("listener missing".into()))
                    }
                    _ => panic!("confirmed listener loss did not trigger a restart"),
                }
            },
            |cause, pid, generation| {
                assert!(state.snapshot.try_lock().is_ok());
                changes.push((cause, pid, generation));
            },
        );
        assert_eq!(probes, 13);
        assert_eq!(changes, [(ReadyCause::SdkProbeRecovered, pid, 2)]);
        let snapshot = state.snapshot.lock().unwrap();
        assert!(!snapshot.ready);
        assert_eq!(snapshot.ready_generation, 2);
        assert!(snapshot.detail.contains("restarting owned child"));
        assert!(snapshot.detail.contains("stage=listener missing"));
    }

    #[test]
    fn image_pin_is_checked_and_cancellation_prevents_spawn() {
        let path =
            std::env::temp_dir().join(format!("prismestra-image-pin-{}", std::process::id()));
        fs::write(&path, b"synthetic executable bytes").unwrap();
        let mut config = fixture();
        config.executable = path.clone();
        let state = Shared {
            snapshot: Mutex::new(Snapshot::default()),
            cancel: AtomicBool::new(false),
            restarting: AtomicBool::new(true),
            wake: Condvar::new(),
            gate: Mutex::new(()),
            #[cfg(windows)]
            argb: Mutex::default(),
        };
        assert!(
            verify_image(&config, &state)
                .unwrap_err()
                .contains("mismatch")
        );
        config.expected_executable_sha256 = Sha256::digest(b"synthetic executable bytes")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        drop(verify_image(&config, &state).unwrap());
        state.cancel.store(true, Ordering::SeqCst);
        assert!(
            verify_image(&config, &state)
                .unwrap_err()
                .contains("cancelled")
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn missing_invalid_and_oversized_config_are_distinct() {
        let path =
            std::env::temp_dir().join(format!("prismestra-managed-config-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        let config = path.join("managed-openrgb.json");
        assert!(Config::read_optional(&path).unwrap().is_none());
        fs::write(&config, b"{}").unwrap();
        assert!(Config::read_optional(&path).is_err());
        fs::write(&config, vec![b' '; 16_385]).unwrap();
        assert!(Config::read_optional(&path).unwrap_err().contains("16 KiB"));
        fs::remove_file(config).unwrap();
        fs::remove_dir(path).unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn saved_windows_config_requires_an_exe_extension() {
        let directory = std::env::temp_dir().join(format!(
            "prismestra-managed-extension-{}-{}",
            std::process::id(),
            crate::clock::monotonic_us()
        ));
        fs::create_dir(&directory).unwrap();
        let saved = directory.join("managed-openrgb.json");
        let bytes = b"inert validation fixture";
        let mut config = fixture();
        config.config_dir = directory.clone();
        config.expected_executable_sha256 = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        for (name, accepted) in [
            ("Open RGB.ExE", true),
            ("OpenRGB.cmd", false),
            ("OpenRGB.bat", false),
            ("OpenRGB.ps1", false),
            ("OpenRGB", false),
        ] {
            config.executable = directory.join(name);
            fs::write(&config.executable, bytes).unwrap();
            fs::write(&saved, serde_json::to_vec(&config).unwrap()).unwrap();
            let result = Config::read_optional(&directory);
            if accepted {
                assert_eq!(result.unwrap().as_ref(), Some(&config));
            } else {
                assert!(result.unwrap_err().contains(".exe extension"), "{name}");
            }
            fs::remove_file(&config.executable).unwrap();
        }
        fs::remove_file(saved).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn foreign_endpoint_is_never_adopted_lock_is_exclusive_and_drop_is_responsive() {
        let directory =
            std::env::temp_dir().join(format!("prismestra-managed-foreign-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let executable = directory.join("fake.exe");
        let image = b"not an executable; occupied endpoint must prevent spawn";
        fs::write(&executable, image).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut config = fixture();
        config.config_dir = directory.clone();
        config.executable = executable.clone();
        config.endpoint = listener.local_addr().unwrap();
        config.expected_executable_sha256 = Sha256::digest(image)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let manager = Manager::start(config.clone()).unwrap();
        assert!(Manager::start(config.clone()).is_err());
        let deadline = Instant::now() + Duration::from_secs(2);
        while !manager.snapshot().detail.contains("foreign listener") && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        let snapshot = manager.snapshot();
        assert!(
            snapshot.detail.contains("foreign listener"),
            "{}",
            snapshot.detail
        );
        assert!(!snapshot.ready);
        assert_eq!(snapshot.ready_generation, 0);
        assert_eq!(snapshot.backend_pid, None);
        manager.stop_restarting();
        let began = Instant::now();
        drop(manager);
        assert!(began.elapsed() < Duration::from_secs(1));
        assert!(listener_owned(config.endpoint, std::process::id()));
        drop(listener);
        let manager = Manager::start(config).unwrap();
        manager.stop_restarting();
        drop(manager);
        fs::remove_file(executable).unwrap();
        fs::remove_file(directory.join("prismestra-manager.lock")).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    #[ignore = "fixture process; launched only by owned_child_drop test"]
    fn fake_child_wait() {
        let _listener = std::env::var("PRISMESTRA_TEST_BACKEND_ENDPOINT")
            .ok()
            .map(|endpoint| {
                let listener = TcpListener::bind(endpoint).unwrap();
                fs::write(
                    std::env::var_os("PRISMESTRA_TEST_BACKEND_READY").unwrap(),
                    b"ready",
                )
                .unwrap();
                listener
            });
        thread::sleep(Duration::from_secs(60));
    }

    #[test]
    #[ignore = "fixture process; launched only by owned_child EOF test"]
    fn fake_child_exits_on_stdin_eof() {
        fs::write(
            std::env::var_os("PRISMESTRA_TEST_EOF_READY").unwrap(),
            b"ready",
        )
        .unwrap();
        let mut input = Vec::new();
        std::io::stdin().read_to_end(&mut input).unwrap();
        assert!(
            input.is_empty(),
            "parent must close the pipe, never send commands"
        );
        if let Ok(delay) = std::env::var("PRISMESTRA_TEST_EOF_DELAY_MS") {
            thread::sleep(Duration::from_millis(delay.parse().unwrap()));
        }
        fs::write(
            std::env::var_os("PRISMESTRA_TEST_EOF_EXIT").unwrap(),
            b"clean EOF",
        )
        .unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn owned_child_eof_exits_cleanly_and_uncooperative_child_is_bounded() {
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            System::Threading::{OpenProcess, WaitForSingleObject},
        };
        let directory = std::env::temp_dir().join(format!(
            "prismestra-eof-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let ready = directory.join("ready");
        let exit = directory.join("exit");
        let image = std::env::current_exe().unwrap();
        // A real child taking more than the old three-second budget must finish
        // its EOF cleanup and exit normally, rather than being killed mid-drain.
        for delay_ms in [0, 3_200] {
            let mut command = Command::new(&image);
            command
                .args([
                    "--exact",
                    "app::managed_backend::tests::fake_child_exits_on_stdin_eof",
                    "--ignored",
                ])
                .env("PRISMESTRA_TEST_EOF_READY", &ready)
                .env("PRISMESTRA_TEST_EOF_EXIT", &exit)
                .env("PRISMESTRA_TEST_EOF_DELAY_MS", delay_ms.to_string())
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let mut owned = spawn_owned(&mut command, regular_file(&image).unwrap()).unwrap();
            assert_eq!(owned.shutdown_grace, Duration::from_secs(30));
            let deadline = Instant::now() + Duration::from_secs(5);
            while !ready.exists() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            assert!(ready.exists(), "EOF fixture did not initialize");
            let handle = unsafe { OpenProcess(0x0010_0000, 0, owned.child.id()) };
            assert!(!handle.is_null());
            let began = Instant::now();
            assert!(owned.shutdown());
            assert!(began.elapsed() >= Duration::from_millis(delay_ms));
            assert!(began.elapsed() < Duration::from_millis(delay_ms) + Duration::from_secs(2));
            assert_eq!(fs::read(&exit).unwrap(), b"clean EOF");
            assert_eq!(unsafe { WaitForSingleObject(handle, 0) }, 0);
            unsafe {
                CloseHandle(handle);
            }
            fs::remove_file(&ready).unwrap();
            fs::remove_file(&exit).unwrap();
        }

        // This existing fixture deliberately ignores stdin and sleeps. The same
        // retained process handle must signal after the injected short fallback.
        let mut command = Command::new(&image);
        command
            .args([
                "--exact",
                "app::managed_backend::tests::fake_child_wait",
                "--ignored",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut owned = spawn_owned(&mut command, regular_file(&image).unwrap()).unwrap();
        owned.shutdown_grace = Duration::from_millis(100);
        let handle = unsafe { OpenProcess(0x0010_0000, 0, owned.child.id()) };
        assert!(!handle.is_null());
        let began = Instant::now();
        assert!(owned.shutdown());
        assert!(began.elapsed() >= Duration::from_millis(100));
        assert!(began.elapsed() < Duration::from_secs(2));
        assert_eq!(unsafe { WaitForSingleObject(handle, 0) }, 0);
        unsafe {
            CloseHandle(handle);
        }
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "fixture owner; launched only by hard_owner_crash test"]
    fn fake_owner_wait() {
        let image = std::env::current_exe().unwrap();
        let mut command = Command::new(&image);
        command
            .args([
                "--exact",
                "app::managed_backend::tests::fake_child_wait",
                "--ignored",
            ])
            // Even with the cooperative pipe open, owner TerminateProcess must
            // still close the job and kill an uncooperative backend immediately.
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let owned = spawn_owned(&mut command, regular_file(&image).unwrap()).unwrap();
        fs::write(
            std::env::var_os("PRISMESTRA_TEST_OWNER_PID_FILE").unwrap(),
            owned.child.id().to_string(),
        )
        .unwrap();
        thread::sleep(Duration::from_secs(60));
        drop(owned);
    }

    #[test]
    #[cfg(windows)]
    fn hard_owner_crash_kills_job_backend_and_releases_port() {
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            System::Threading::{OpenProcess, WaitForSingleObject},
        };
        let directory =
            std::env::temp_dir().join(format!("prismestra-owner-crash-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let pid_file = directory.join("pid");
        let ready_file = directory.join("ready");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "app::managed_backend::tests::fake_owner_wait",
                "--ignored",
            ])
            .env("PRISMESTRA_TEST_BACKEND_ENDPOINT", address.to_string())
            .env("PRISMESTRA_TEST_BACKEND_READY", &ready_file)
            .env("PRISMESTRA_TEST_OWNER_PID_FILE", &pid_file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
        struct TestOwner(Child);
        impl Drop for TestOwner {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut owner = TestOwner(command.spawn().unwrap());
        let deadline = Instant::now() + Duration::from_secs(5);
        while !(pid_file.exists() && ready_file.exists()) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(ready_file.exists(), "fake backend did not become ready");
        let backend_pid: u32 = fs::read_to_string(&pid_file).unwrap().parse().unwrap();
        assert_eq!(listener_owner(address).unwrap(), Some(backend_pid));
        let backend = unsafe { OpenProcess(0x0010_0000, 0, backend_pid) };
        assert!(!backend.is_null());
        // TerminateProcess bypasses Rust Drop in owner. Only job handle closure
        // in the kernel can terminate the backend in this test.
        owner.0.kill().unwrap();
        owner.0.wait().unwrap();
        let result = unsafe { WaitForSingleObject(backend, 1000) };
        unsafe {
            CloseHandle(backend);
        }
        assert_eq!(result, 0, "backend survived owner hard crash");
        let rebound =
            TcpListener::bind(address).expect("backend listener remained after owner crash");
        drop(rebound);
        fs::remove_file(pid_file).unwrap();
        fs::remove_file(ready_file).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn owned_child_drop_terminates_and_reaps_only_its_process() {
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            System::Threading::{OpenProcess, WaitForSingleObject},
        };
        let image = std::env::current_exe().unwrap();
        let mut command = Command::new(&image);
        command
            .args([
                "--exact",
                "app::managed_backend::tests::fake_child_wait",
                "--ignored",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
        let owned = spawn_owned(&mut command, regular_file(&image).unwrap()).unwrap();
        let handle = unsafe { OpenProcess(0x0010_0000, 0, owned.child.id()) };
        assert!(!handle.is_null());
        let began = Instant::now();
        drop(owned);
        assert!(began.elapsed() < Duration::from_secs(1));
        assert_eq!(unsafe { WaitForSingleObject(handle, 0) }, 0);
        unsafe {
            CloseHandle(handle);
        }
    }
}
