//! Protected Configuration.json transaction for one empty, manually sized channel.
use super::*;
use crate::{
    devices::openrgb::{identity, topology, valid_hash},
    transport::openrgb::{
        ConfirmedZoneSize, MAX_CONTROLLERS, MAX_LEDS, ManualZoneTarget, OpenRgbSession,
        ZoneSizeRequest,
    },
};
use serde_json::json;

const LIMIT: usize = 1024 * 1024;
const JOURNAL_LIMIT: usize = LIMIT * 6 + 512;
const CONFIG: &str = "Configuration.json";
const JOURNAL: &str = "prismestra-argb-pending.json";
const EXACT_LOCATION: &str = "prismestra_require_exact_location";
const MANUAL_SIZE_SET: u32 = 1 << 12;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PendingConfig {
    previous: Option<String>,
    candidate_hash: String,
}

impl PendingConfig {
    fn must_restore(&self, current: Option<&str>) -> Result<bool, String> {
        if current == self.previous.as_deref() {
            return Ok(false);
        }
        if current.is_some_and(|value| digest(value) == self.candidate_hash) {
            return Ok(true);
        }
        Err("Protected ARGB configuration changed during recovery".into())
    }
}

pub(super) struct Change {
    request: ZoneSizeRequest,
    target: ManualZoneTarget,
    previous: Option<String>,
    candidate: String,
}

pub(super) struct Job {
    pub sequence: u64,
    pub pid: u32,
    pub generation: u64,
    pub request: ZoneSizeRequest,
}

#[derive(Default)]
pub(super) struct Queue {
    active: bool,
    pub job: Option<Job>,
    pub prepared: Option<(u64, Change)>,
    pub result: Option<(u64, Result<String, ()>)>,
}

impl Queue {
    pub fn submit(&mut self, job: Job) -> bool {
        if self.active {
            return false;
        }
        self.active = true;
        self.result = None;
        self.job = Some(job);
        true
    }

    pub fn complete(&mut self, sequence: u64, result: Result<ConfirmedZoneSize, String>) {
        self.active = false;
        self.result = Some((
            sequence,
            result.map(|value| value.topology).map_err(|error| {
                eprintln!("Protected manual ARGB save: {error}");
            }),
        ));
    }

    pub fn fail_pending(&mut self, sequence: Option<u64>, message: String) {
        let sequence = sequence
            .or_else(|| self.prepared.take().map(|(sequence, _)| sequence))
            .or_else(|| self.job.take().map(|job| job.sequence));
        if let Some(sequence) = sequence {
            self.complete(sequence, Err(message));
        }
    }
}

impl Shared {
    pub(super) fn argb(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.argb.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(super) fn argb_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst) || !self.restarting.load(Ordering::SeqCst)
    }

    pub(super) fn stage_argb(&self, config: &Config, pid: u32) -> bool {
        let Some(job) = self.argb().job.take() else {
            return false;
        };
        let allow = || {
            if self.argb_cancelled() {
                return false;
            }
            let snapshot = self.snapshot.lock().unwrap_or_else(|p| p.into_inner());
            snapshot.ready
                && snapshot.backend_pid == Some(pid)
                && job.pid == pid
                && job.generation == snapshot.ready_generation
        };
        let result = if allow() {
            Change::prepare(config, pid, job.request.clone(), &|| !allow())
        } else {
            Err("The managed OpenRGB generation changed before ARGB save".into())
        };
        match result {
            Ok(change) if allow() => {
                let mut snapshot = self.snapshot.lock().unwrap_or_else(|p| p.into_inner());
                snapshot.ready = false;
                snapshot.populated_inventory_at = None;
                snapshot.detail = "Managed OpenRGB applying a manual ARGB size".into();
                self.argb().prepared = Some((job.sequence, change));
                true
            }
            result => {
                let error = result
                    .err()
                    .unwrap_or_else(|| "Managed OpenRGB lease changed".into());
                self.argb().complete(job.sequence, Err(error));
                false
            }
        }
    }
}

fn protected_read(path: &Path, limit: usize) -> Result<Option<String>, String> {
    read_configuration(
        path,
        limit,
        super::super::installed_policy::check_protected_config_file,
    )
}

fn read_configuration(
    path: &Path,
    limit: usize,
    check: impl FnOnce(&File, &Path) -> Result<(), String>,
) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(err(error)),
        Ok(_) => {}
    }
    let file = regular_file(path)?;
    check(&file, path)?;
    let mut buffer = String::new();
    file.take(limit as u64 + 1)
        .read_to_string(&mut buffer)
        .map_err(err)?;
    if buffer.len() > limit {
        return Err("Manual ARGB configuration exceeds its size limit".into());
    }
    Ok(Some(buffer))
}

fn digest(bytes: &str) -> String {
    Sha256::digest(bytes.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

// Called only under the installed manager's exclusive lock, with no child alive.
pub(super) fn recover(directory: &Path) -> Result<(), String> {
    recover_config(directory, protected_read)
}

fn recover_config(
    directory: &Path,
    read: impl Fn(&Path, usize) -> Result<Option<String>, String>,
) -> Result<(), String> {
    let journal = directory.join(JOURNAL);
    let Some(record) = read(&journal, JOURNAL_LIMIT)? else {
        return Ok(());
    };
    let record: PendingConfig = serde_json::from_value(super::super::strict_json::unique_json(
        record.as_bytes(),
        JOURNAL_LIMIT,
    )?)
    .map_err(err)?;
    if !valid_hash(&record.candidate_hash)
        || record.previous.as_ref().is_some_and(|s| s.len() > LIMIT)
    {
        return Err("Invalid pending manual ARGB configuration".into());
    }
    let path = directory.join(CONFIG);
    let current = read(&path, LIMIT)?;
    if record.must_restore(current.as_deref())? {
        match record.previous {
            Some(previous) => crate::storage::atomic_write(&path, previous.as_bytes(), LIMIT),
            None => fs::remove_file(&path),
        }
        .map_err(err)?;
    }
    finish(directory)
}

pub(super) fn finish(directory: &Path) -> Result<(), String> {
    fs::remove_file(directory.join(JOURNAL)).map_err(err)
}

fn read_target(
    endpoint: SocketAddr,
    pid: u32,
    identity: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<ManualZoneTarget, String> {
    if !listener_owned(endpoint, pid) {
        return Err("The selected OpenRGB listener is no longer owned".into());
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut session =
        OpenRgbSession::connect_checked(endpoint, deadline, cancelled, |local, peer| {
            check_connected_sdk_owner(endpoint, local, peer, pid)
        })?;
    let found = session.read_zone_target(identity, deadline, cancelled)?;
    if cancelled() || !listener_owned(endpoint, pid) {
        return Err("The OpenRGB owner changed during the SDK read".into());
    }
    Ok(found)
}

impl Change {
    pub(super) fn prepare(
        config: &Config,
        pid: u32,
        request: ZoneSizeRequest,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, String> {
        let target = read_target(config.endpoint, pid, &request.controller, cancelled)?;
        let previous = protected_read(&config.config_dir.join(CONFIG), LIMIT)?;
        let candidate = candidate(&request, &target, previous.as_deref())?;
        Ok(Self {
            request,
            target,
            previous,
            candidate,
        })
    }

    pub(super) fn publish(&self, directory: &Path) -> Result<(), String> {
        self.publish_config(directory, protected_read)
    }

    fn publish_config(
        &self,
        directory: &Path,
        read: impl FnOnce(&Path, usize) -> Result<Option<String>, String>,
    ) -> Result<(), String> {
        let path = directory.join(CONFIG);
        if read(&path, LIMIT)? != self.previous {
            return Err("Protected ARGB configuration changed before write".into());
        }
        let pending = PendingConfig {
            previous: self.previous.clone(),
            candidate_hash: digest(&self.candidate),
        };
        let journal = serde_json::to_vec(&pending).map_err(err)?;
        crate::storage::atomic_create(&directory.join(JOURNAL), &journal, JOURNAL_LIMIT)
            .map_err(err)?;
        if self.previous.is_some() {
            crate::storage::atomic_write(&path, self.candidate.as_bytes(), LIMIT)
        } else {
            crate::storage::atomic_create(&path, self.candidate.as_bytes(), LIMIT)
        }
        .map_err(err)
    }

    pub(super) fn confirm_after_restart(
        &self,
        config: &Config,
        owned: &mut OwnedChild,
        state: &Shared,
        deadline: Instant,
    ) -> Result<ConfirmedZoneSize, String> {
        let pid = owned.child.id();
        let cancelled = || state.argb_cancelled() || Instant::now() >= deadline;
        while !cancelled() && owned.child.try_wait().map_err(err)?.is_none() {
            if let Ok(observed) =
                read_target(config.endpoint, pid, &self.request.controller, &cancelled)
                && let Ok(confirmed) = confirm(&self.request, &self.target, &observed)
            {
                if cancelled() || !listener_owned(config.endpoint, pid) {
                    break;
                }
                if protected_read(&config.config_dir.join(CONFIG), LIMIT)?.as_deref()
                    != Some(self.candidate.as_str())
                {
                    return Err(
                        "Protected ARGB configuration changed before SDK6 confirmation".into(),
                    );
                }
                if cancelled() {
                    break;
                }
                finish(&config.config_dir)?;
                return Ok(confirmed);
            }
            thread::sleep(POLL);
        }
        Err("OpenRGB did not confirm the requested single-zone change after restart".into())
    }
}

fn candidate(
    request: &ZoneSizeRequest,
    target: &ManualZoneTarget,
    previous: Option<&str>,
) -> Result<String, String> {
    let info = &target.info;
    if !request.matches(info, &target.inventory) || info.zones.len() != target.limits.len() {
        return Err("The physical controller, topology or manual LED range changed".into());
    }
    let mut config = match previous {
        Some(previous) => super::super::strict_json::unique_json(previous.as_bytes(), LIMIT)?,
        None => {
            json!({"profile_version":6,"profile_name":"Controller Configuration","controllers":[]})
        }
    };
    if config["profile_version"] != 6
        || config["profile_name"] != "Controller Configuration"
        || config.get("prismestra_expected_topology").is_some()
    {
        return Err("Unsupported or pending protected OpenRGB configuration".into());
    }
    let records = config["controllers"]
        .as_array_mut()
        .filter(|records| records.len() <= MAX_CONTROLLERS)
        .ok_or("Invalid protected OpenRGB controller records")?;
    let mut record = json!({
        "name":info.name,"vendor":info.vendor,"serial":info.serial,"location":info.location,
        "description":target.description,"version":target.version,"type":0,"flags":1,"active_mode":0,
        "configuration":{(EXACT_LOCATION):true},"zones":[]
    });
    let mut zones = Vec::new();
    for (zone, &(min, max)) in info.zones.iter().zip(&target.limits) {
        let kind = match zone.kind.as_str() {
            "Single" => 0,
            "Linear" => 1,
            _ => return Err("Unsupported neighboring OpenRGB zone".into()),
        };
        zones.push(
            json!({"name":zone.name,"type":kind,"flags":0,"leds_min":min,
            "leds_max":max,"leds_count":zone.leds,"active_mode":0,
            "matrix_map":{"width":0,"height":0}}),
        );
    }
    if info.leds + request.leds > MAX_LEDS {
        return Err("The requested size exceeds the OpenRGB controller LED limit".into());
    }

    // The pinned loader matches legacy HID records without comparing location.
    // Change only a single exact entry with the size-only shape we generate.
    let mut matching_record = None;
    for (index, existing) in records.iter().enumerate() {
        let exact = existing["configuration"][EXACT_LOCATION] == true;
        if existing["type"] != 0
            || existing["description"] != target.description
            || existing["version"] != target.version
            || existing["serial"] != info.serial
            || (exact
                && (existing["location"] != info.location || existing["vendor"] != info.vendor))
            || (existing["name"] != info.name
                && (exact || existing["flags"].as_u64().unwrap_or_default() & (1 << 24) == 0))
        {
            continue;
        }
        if !exact || matching_record.replace(index).is_some() {
            return Err(
                "Protected configuration already matches this controller ambiguously".into(),
            );
        }
        let saved = existing["zones"]
            .as_array()
            .ok_or("Invalid saved zone configuration")?;
        if saved.len() != zones.len() {
            return Err("Saved OpenRGB zone layout changed".into());
        }
        for (observed, saved) in zones.iter_mut().zip(saved) {
            if saved["flags"] == MANUAL_SIZE_SET
                && observed["leds_count"].as_u64().unwrap_or(0) > 0
                && observed["type"] == 1
            {
                observed["flags"] = json!(MANUAL_SIZE_SET);
            }
        }
        record["zones"] = json!(zones);
        if *existing != record {
            return Err(
                "Saved OpenRGB controller is not the expected size-only configuration".into(),
            );
        }
    }
    let selected = zones
        .get_mut(request.zone)
        .ok_or("Selected zone is missing")?;
    selected["flags"] = json!(MANUAL_SIZE_SET);
    selected["leds_count"] = json!(request.leds);
    record["zones"] = json!(zones);
    if let Some(index) = matching_record {
        records[index] = record;
    } else if records.len() < MAX_CONTROLLERS {
        records.push(record);
    } else {
        return Err("Protected OpenRGB configuration has too many controllers".into());
    }
    let bytes = serde_json::to_string(&config).map_err(err)?;
    if bytes.len() > LIMIT {
        return Err("Protected OpenRGB configuration exceeds its size limit".into());
    }
    Ok(bytes)
}

fn confirm(
    request: &ZoneSizeRequest,
    previous: &ManualZoneTarget,
    found: &ManualZoneTarget,
) -> Result<ConfirmedZoneSize, String> {
    let before = &previous.info;
    let after = &found.info;
    if identity(after) != request.controller
        || !after.supports_direct
        || previous.description != found.description
        || previous.version != found.version
        || previous.limits != found.limits
        || before.zones.len() != after.zones.len()
        || after.leds != before.leds + request.leds
        || after.led_names.len() != after.leds
    {
        return Err("SDK6 did not confirm the requested physical controller and size".into());
    }
    let mut offset = 0;
    for (old, new) in before.zones.iter().zip(&after.zones) {
        let selected = old.id == request.zone;
        let count = if selected { request.leds } else { old.leds };
        if old.id != new.id
            || old.name != new.name
            || old.kind != new.kind
            || new.led_offset != offset
            || new.leds != count
            || new.reported_leds != count
            || new.matrix.is_some()
            || new.reported_matrix.is_some()
            || (!selected
                && after.led_names.get(offset..offset + count)
                    != before.led_names.get(old.led_offset..old.led_offset + count))
        {
            return Err("SDK6 readback differs from the requested single-zone change".into());
        }
        offset += count;
    }
    if offset != after.leds {
        return Err("SDK6 readback does not cover the whole controller".into());
    }
    Ok(ConfirmedZoneSize {
        controller: request.controller.clone(),
        topology: topology(after),
        zone: request.zone,
        leds: request.leds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::openrgb::{ChannelInventory, ControllerInfo, ZoneChannel, ZoneInfo};
    use serde_json::Value;

    fn target(counts: [usize; 3]) -> ManualZoneTarget {
        let mut offset = 0;
        let mut names = Vec::new();
        let mut channels = Vec::new();
        let mut zones = Vec::new();
        for (index, count) in counts.into_iter().enumerate() {
            let fixed = index == 2;
            let label = format!("Fixture Zone {index}");
            names.extend((0..count).map(|local| format!("{label} LED {local}")));
            channels.push(ZoneChannel {
                id: index.to_string(),
                label: label.clone(),
                leds: count,
                mode: if fixed { "autoUnsupported" } else { "manual" },
                min: usize::from(!fixed),
                max: if fixed { 0 } else { 64 },
                empty_manual: !fixed && count == 0,
            });
            zones.push(ZoneInfo {
                id: index,
                name: label,
                kind: if fixed { "Single" } else { "Linear" }.into(),
                leds: count,
                reported_leds: count,
                led_offset: offset,
                matrix: None,
                reported_matrix: None,
                matrix_warning: None,
            });
            offset += count;
        }
        let info = ControllerInfo {
            id: 4,
            name: "Fixture board".into(),
            vendor: "Example".into(),
            serial: "FAKE".into(),
            location: "HID: fixture".into(),
            kind: "Motherboard".into(),
            leds: offset,
            led_names: names,
            zones,
            supports_direct: true,
        };
        ManualZoneTarget {
            inventory: ChannelInventory {
                topology: topology(&info),
                channels,
            },
            info,
            description: "Test board".into(),
            version: "v1".into(),
            limits: vec![(0, 64), (0, 64), (1, 1)],
        }
    }

    fn request(target: &ManualZoneTarget, zone: usize) -> ZoneSizeRequest {
        ZoneSizeRequest {
            controller: identity(&target.info),
            expected_topology: target.inventory.topology.clone(),
            zone,
            leds: 8,
            min: 1,
            max: 64,
        }
    }

    #[test]
    fn writes_only_the_empty_channel_and_preserves_a_previously_set_neighbor() {
        let initial = target([0, 0, 1]);
        let original = json!({"profile_version":6,"profile_name":"Controller Configuration",
            "controllers":[{"name":"Independent controller","type":3,"zones":[]}]});
        let first = request(&initial, 0);
        let bytes = candidate(&first, &initial, Some(&original.to_string())).unwrap();
        let record: Value = serde_json::from_str(&bytes).unwrap();
        let controller = &record["controllers"][1];
        assert_eq!(record["controllers"][0], original["controllers"][0]);
        assert_eq!(controller["configuration"][EXACT_LOCATION], true);
        assert_eq!(controller["zones"][0]["leds_min"], 0);
        assert_eq!(controller["zones"][0]["leds_count"], 8);
        assert_eq!(controller["zones"][1]["flags"], 0);
        assert_eq!(controller["zones"][2]["leds_count"], 1);
        let next = target([8, 0, 1]);
        let second = request(&next, 1);
        let bytes = candidate(&second, &next, Some(&bytes)).unwrap();
        let updated: Value = serde_json::from_str(&bytes).unwrap();
        assert_eq!(
            updated["controllers"][1]["zones"][0],
            controller["zones"][0]
        );
        assert_eq!(
            updated["controllers"][1]["zones"][1]["flags"],
            MANUAL_SIZE_SET
        );
        assert_eq!(
            updated["controllers"][1]["zones"][2],
            controller["zones"][2]
        );
    }

    #[test]
    fn rejects_stale_identity_topology_bounds_and_legacy_shadowing() {
        let initial = target([0, 0, 1]);
        let mut request = request(&initial, 0);
        assert!(candidate(&request, &initial, None).is_ok());
        request.max = 63;
        assert!(candidate(&request, &initial, None).is_err());
        request.max = 64;
        request.expected_topology = "0".repeat(64);
        assert!(candidate(&request, &initial, None).is_err());
        request.expected_topology = initial.inventory.topology.clone();
        request.controller = "0".repeat(64);
        assert!(candidate(&request, &initial, None).is_err());
        request.controller = identity(&initial.info);
        let mut legacy: Value =
            serde_json::from_str(&candidate(&request, &initial, None).unwrap()).unwrap();
        legacy["controllers"][0]["location"] = json!("HID: another physical path");
        legacy["controllers"][0]["configuration"] = json!({});
        assert!(candidate(&request, &initial, Some(&legacy.to_string())).is_err());
    }

    #[test]
    fn protected_configuration_accepts_the_first_leds_on_an_empty_controller() {
        let before = target([0, 0, 0]);
        let request = request(&before, 0);
        let bytes = candidate(&request, &before, None).unwrap();
        let record: Value = serde_json::from_str(&bytes).unwrap();
        assert_eq!(record["controllers"][0]["zones"][0]["leds_count"], 8);
        assert_eq!(record["controllers"][0]["zones"][1]["leds_count"], 0);
        assert!(confirm(&request, &before, &before).is_err());
        assert_eq!(
            confirm(&request, &before, &target([8, 0, 0])).unwrap().leds,
            8
        );
    }

    #[test]
    fn confirmation_requires_the_fresh_count_and_unchanged_neighbor_map() {
        let before = target([0, 0, 1]);
        let request = request(&before, 0);
        let mut after = target([8, 0, 1]);
        after.info.id = 31;
        assert_eq!(
            confirm(&request, &before, &after).unwrap().topology,
            topology(&after.info)
        );
        assert!(confirm(&request, &before, &before).is_err());
        assert!(confirm(&request, &before, &target([7, 0, 1])).is_err());
        after.info.led_names[8] = "Changed fixed LED".into();
        assert!(confirm(&request, &before, &after).is_err());
    }

    #[test]
    fn recovery_restores_only_the_unverified_candidate() {
        let journal = PendingConfig {
            previous: Some("previous".into()),
            candidate_hash: digest("candidate"),
        };
        assert!(!journal.must_restore(Some("previous")).unwrap());
        assert!(journal.must_restore(Some("candidate")).unwrap());
        assert!(journal.must_restore(Some("changed concurrently")).is_err());
        let new_file = PendingConfig {
            previous: None,
            ..journal
        };
        assert!(!new_file.must_restore(None).unwrap());
        assert!(new_file.must_restore(Some("candidate")).unwrap());
    }

    #[test]
    fn interrupted_save_rolls_back_the_durable_file_without_replacing_concurrent_bytes() {
        let scratch = Path::new(env!("CARGO_MANIFEST_DIR")).join("work");
        fs::create_dir_all(&scratch).unwrap();
        let directory = scratch.join(format!("argb-protected-transaction-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let target = target([0, 0, 1]);
        let request = request(&target, 0);
        let previous =
            r#"{"profile_version":6,"profile_name":"Controller Configuration","controllers":[]}"#;
        let candidate = candidate(&request, &target, Some(previous)).unwrap();
        let change = Change {
            request,
            target,
            candidate,
            previous: Some(previous.to_owned()),
        };
        let read = |path: &Path, limit| read_configuration(path, limit, |_, _| Ok(()));
        let path = directory.join(CONFIG);
        fs::write(&path, previous).unwrap();
        change.publish_config(&directory, read).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), change.candidate);
        assert!(directory.join(JOURNAL).is_file());
        recover_config(&directory, read).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), previous);
        assert!(!directory.join(JOURNAL).exists());

        change.publish_config(&directory, read).unwrap();
        let concurrent = "independent protected edit";
        fs::write(&path, concurrent).unwrap();
        assert!(recover_config(&directory, read).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), concurrent);
        assert!(directory.join(JOURNAL).is_file());
        fs::remove_file(path).unwrap();
        fs::remove_file(directory.join(JOURNAL)).unwrap();
        fs::remove_dir(&directory).unwrap();
    }
}
