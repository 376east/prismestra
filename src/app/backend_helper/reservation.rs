//! The resident's exclusive profile lock serializes this Windows state directory.
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

use serde::{Deserialize, Serialize};

use super::{Request, exclusive_backend_lock, ipc::CloseTicket, read_json_typed};
use crate::{
    app::{
        installed::checked_local_path, installed_policy::InstalledPolicy, strict_json::unique_json,
    },
    storage,
};

const RECORD: &str = "managed-rgb-reservation";
const LOCK: &str = "managed-rgb-reservation.lock";
const RECORD_LIMIT: usize = 16 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u32,
    token: String,
    close: Option<CloseTicket>,
}

impl Record {
    fn read(path: &Path) -> io::Result<Self> {
        let path = checked_local_path(path)?;
        let mut bytes = Vec::new();
        File::open(path)?
            .take(RECORD_LIMIT as u64 + 1)
            .read_to_end(&mut bytes)?;
        let value = unique_json(&bytes, RECORD_LIMIT).map_err(io::Error::other)?;
        let record: Self = serde_json::from_value(value).map_err(io::Error::other)?;
        if record.version != 1 || !record.token.starts_with("prismestra-managed-") {
            return Err(io::Error::other("Unknown managed OpenRGB reservation"));
        }
        Ok(record)
    }

    fn verified_close(&self, request: &Request) -> Option<&CloseTicket> {
        self.close
            .as_ref()
            .filter(|ticket| ticket.nonce == self.token && ticket.matches_request(request))
    }
}

pub(super) struct Reservation {
    path: PathBuf,
    created: Option<String>,
    // Serialize Backend::start and retirement, including a previous owner still dropping.
    _lock: File,
}

impl Reservation {
    pub(super) fn acquire(state_dir: &Path) -> Result<Self, String> {
        let state = checked_local_path(state_dir).map_err(|error| error.to_string())?;
        let lock = exclusive_backend_lock(&state, LOCK)?;
        let path = state.join(RECORD);
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                if !Record::read(&path).is_ok_and(|record| reconcile_locked(&state, &path, record))
                {
                    return Err(
                        "The previous managed OpenRGB owner has not been confirmed to exit".into(),
                    );
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Read managed OpenRGB ownership: {error}")),
        }
        let identity = super::identity(std::process::id())?;
        let token = format!(
            "prismestra-managed-{}-{}-{}",
            identity.pid,
            identity.created,
            super::NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let bytes = serde_json::to_vec(&Record {
            version: 1,
            token: token.clone(),
            close: None,
        })
        .map_err(|error| error.to_string())?;
        storage::atomic_create(&path, &bytes, RECORD_LIMIT)
            .map_err(|error| format!("Reserve managed OpenRGB ownership: {error}"))?;
        Ok(Self {
            path,
            created: Some(token),
            _lock: lock,
        })
    }

    pub(super) fn token(&self) -> Option<&str> {
        self.created.as_deref()
    }

    pub(super) fn can_retire(&self) -> bool {
        self.token().is_some()
    }

    pub(super) fn record_exit(&self, ticket: &CloseTicket) -> Result<(), String> {
        let mut record = Record::read(&self.path).map_err(|error| error.to_string())?;
        if Some(record.token.as_str()) != self.token()
            || record.token != ticket.nonce
            || record.close.is_some()
        {
            return Err("Managed OpenRGB reservation changed before recording Exit".into());
        }
        record.close = Some(ticket.clone());
        let bytes = serde_json::to_vec(&record).map_err(|error| error.to_string())?;
        storage::atomic_write(&self.path, &bytes, RECORD_LIMIT).map_err(|error| error.to_string())
    }

    pub(super) fn retire(&mut self) -> bool {
        let Some(token) = self.created.take() else {
            return false;
        };
        Record::read(&self.path).is_ok_and(|record| record.token == token)
            && fs::remove_file(&self.path).is_ok()
    }

    pub(super) fn blocks_direct(state_dir: &Path) -> bool {
        let path = state_dir.join(RECORD);
        if fs::symlink_metadata(&path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
            return false;
        }
        let Ok(record) = Record::read(&path) else {
            return true;
        };
        if record.close.is_none() {
            return true;
        }
        let Ok(state) = checked_local_path(state_dir) else {
            return true;
        };
        let Ok(_lock) = exclusive_backend_lock(&state, LOCK) else {
            return true;
        };
        !reconcile_locked(&state, &path, record)
    }
}

// An installed helper cannot start Manager until the resident worker completes an
// authenticated Heartbeat. If worker startup fails, its otherwise unused marker can retire.
pub(super) struct PendingIpcReservation(Option<Reservation>);

impl PendingIpcReservation {
    pub(super) fn new(reservation: Reservation) -> Self {
        Self(Some(reservation))
    }

    pub(super) fn token(&self) -> Option<&str> {
        self.0.as_ref().and_then(Reservation::token)
    }

    pub(super) fn activate(mut self) -> Reservation {
        self.0.take().expect("pending IPC reservation")
    }
}

impl Drop for PendingIpcReservation {
    fn drop(&mut self) {
        if let Some(mut reservation) = self.0.take() {
            reservation.retire();
        }
    }
}

fn reconcile_locked(state: &Path, path: &Path, expected: Record) -> bool {
    let Ok(request) = read_json_typed::<Request>(&state.join("owner-request.json")) else {
        return false;
    };
    let Some(ticket) = expected.verified_close(&request) else {
        return false;
    };
    let Ok(image) = std::env::current_exe().and_then(|image| checked_local_path(&image)) else {
        return false;
    };
    if !image
        .as_os_str()
        .eq_ignore_ascii_case(ticket.owner.executable.as_os_str())
    {
        return false;
    }
    let Some(install_dir) = image.parent() else {
        return false;
    };
    let Ok(Some(policy)) = InstalledPolicy::client(state, install_dir) else {
        return false;
    };
    reconcile_exit(
        path,
        ticket,
        &policy.outbox,
        || super::ipc::prior_retirement_observed(&policy.outbox, ticket),
        || {
            super::retry::reinstalled_processes_absent(
                [ticket.owner.pid, ticket.helper.pid],
                &image,
                &policy.backend,
            )
        },
        || super::super::managed_backend::reserve_listener_conflict(policy.endpoint),
    )
}

fn reconcile_exit(
    path: &Path,
    ticket: &CloseTicket,
    outbox: &Path,
    old_retirement: impl FnOnce() -> bool,
    processes_absent: impl FnOnce() -> bool,
    listener_conflict: impl FnOnce() -> Result<Option<u32>, String>,
) -> bool {
    // Reinstall can replace the verified protected outbox, taking the old
    // proof with it. An empty outbox also excludes the manager's exclusive
    // ownership file. Only accept that case with an independent OS drain check.
    let empty_outbox = || fs::read_dir(outbox).is_ok_and(|mut entries| entries.next().is_none());
    (old_retirement()
        || (empty_outbox()
            && processes_absent()
            && matches!(listener_conflict(), Ok(None))
            && empty_outbox()))
        && Record::read(path).is_ok_and(|current| {
            current.token == ticket.nonce && current.close.as_ref() == Some(ticket)
        })
        && fs::remove_file(path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reinstalls_keep_the_profile_but_replace_the_protected_outbox() {
        let (_fixture, profile, _, _) = crate::app::installed::tests::fresh_profile();
        let profile_bytes = fs::read(&profile).unwrap();
        let root = profile.parent().unwrap();
        let path = root.join(RECORD);
        let outbox = root.join("outbox");
        fs::create_dir(&outbox).unwrap();
        let executable = r"C:\Program Files\Prismestra\Prismestra.exe";
        let owner = serde_json::json!({"pid":11,"created":10,"executable":executable});
        let helper = serde_json::json!({"pid":12,"created":20,"executable":executable});
        let token = "prismestra-managed-11-10-1";
        let record = serde_json::json!({"version":1,"token":token,"close": {
            "nonce":token,"owner":owner,"helper":helper,"command":{"sequence":3,"sent_at":40}
        }});
        let request: Request = serde_json::from_value(serde_json::json!({
            "version":super::super::clock::PROTOCOL,"clock_domain":super::super::clock::DOMAIN,
            "nonce":token,"parent":owner,"timestamp_ms":30,"previous_timestamp_ms":null,
            "restarting":false
        }))
        .unwrap();
        let write_marker = || fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
        write_marker();
        let expected = Record::read(&path).unwrap();
        let ticket = expected.verified_close(&request).unwrap();
        fn reconcile_fixture(
            path: &Path,
            ticket: &CloseTicket,
            outbox: &Path,
            old_retirement: impl FnOnce() -> bool,
            processes_absent: impl FnOnce() -> bool,
        ) -> bool {
            reconcile_exit(
                path,
                ticket,
                outbox,
                old_retirement,
                processes_absent,
                || Ok(None),
            )
        }
        let offer = outbox.join("helper-ipc-offer.json");
        let terminal = outbox.join("helper-ipc-retirement.json");
        let manager = outbox.join("prismestra-manager.lock");
        for file in [&offer, &terminal, &manager] {
            fs::write(file, b"old protected state").unwrap();
        }
        // Uninstall removes only the protected policy/outbox. The user profile
        // and its exact Exit reservation survive and are seen on reinstall.
        for file in [&offer, &terminal, &manager] {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(&outbox).unwrap();
        assert!(!reconcile_fixture(
            &path,
            ticket,
            &outbox,
            || false,
            || true
        ));
        fs::create_dir(&outbox).unwrap();
        assert!(reconcile_fixture(&path, ticket, &outbox, || false, || true));
        assert!(!path.exists());
        write_marker();

        for file in [&offer, &terminal, &manager] {
            fs::write(file, b"unverified protected state").unwrap();
            assert!(!reconcile_fixture(
                &path,
                ticket,
                &outbox,
                || false,
                || true
            ));
            assert!(path.exists());
            fs::remove_file(file).unwrap();
        }
        assert!(!reconcile_fixture(
            &path,
            ticket,
            &outbox,
            || false,
            || {
                use std::ffi::OsStr;
                !super::super::retry::installed_image_conflicts(
                    OsStr::new("OPENRGB.exe"),
                    Some(OsStr::new("OpenRGB.exe")),
                    OsStr::new(r"\Device\FixtureVolume\Prismestra\OpenRGB.exe"),
                    || None,
                )
            }
        ));
        assert!(path.exists());
        assert!(!reconcile_fixture(
            &path,
            ticket,
            &outbox,
            || false,
            || {
                fs::write(&manager, b"a manager acquired ownership").unwrap();
                true
            }
        ));
        fs::remove_file(&manager).unwrap();
        assert!(!reconcile_fixture(
            &path,
            ticket,
            &outbox,
            || false,
            || {
                fs::write(
                    &path,
                    br#"{"version":1,"token":"prismestra-managed-other","close":null}"#,
                )
                .unwrap();
                true
            }
        ));
        assert!(Record::read(&path).unwrap().close.is_none());
        write_marker();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = listener.local_addr().unwrap();
        let probe = || super::super::super::managed_backend::reserve_listener_conflict(endpoint);
        assert!(!reconcile_exit(
            &path,
            ticket,
            &outbox,
            || false,
            || true,
            probe
        ));
        assert!(path.exists());
        assert!(!reconcile_exit(
            &path,
            ticket,
            &outbox,
            || false,
            || true,
            || Err("unavailable".into())
        ));
        assert!(path.exists());
        drop(listener);
        assert!(reconcile_exit(
            &path,
            ticket,
            &outbox,
            || false,
            || true,
            probe
        ));
        assert!(!path.exists());
        assert_eq!(fs::read(profile).unwrap(), profile_bytes);
    }
}
