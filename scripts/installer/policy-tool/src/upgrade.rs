use crate::{
    display_error, hash_pin, identity,
    install::{
        PayloadFiles, ensure_directory, preserve_interrupted_copy, protected_digest, read_payload,
        write_protected,
    },
    private_entry, protected_chain, read_json, read_policy_state,
    upgrade_policy::{self, ManagedState},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const TARGET_NAME: &str = "Prismestra-Update-Target.json";
const JOURNAL_NAME: &str = "update-pending.json";
const COMPONENT: &str = "components/openrgb";
const APP_FILES: [&str; 5] = [
    "Prismestra.exe",
    "install-manifest.json",
    "components/openrgb/component-manifest.json",
    "Prismestra-Setup-Policy.exe",
    "Prismestra-Legacy-Startup.exe",
];
const TARGET_LIMIT: usize = 512 * 1024;
const JOURNAL_LIMIT: usize = 2 * TARGET_LIMIT + 4096;
const MAX_INTERRUPTED_COPIES: usize = 128;
const RECOVERY_FOLDER: &str = "Prismestra-Setup-Recovery";

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    app_sha256: String,
    install_manifest_sha256: String,
    component_manifest_sha256: String,
    policy_tool_sha256: String,
    legacy_startup_sha256: String,
    runtime_sha256: BTreeMap<String, String>,
}

impl Payload {
    fn app_pins(&self) -> [&str; 5] {
        [
            &self.app_sha256,
            &self.install_manifest_sha256,
            &self.component_manifest_sha256,
            &self.policy_tool_sha256,
            &self.legacy_startup_sha256,
        ]
    }

    fn validate(&self) -> Result<(), String> {
        let mut names = BTreeSet::new();
        if self.app_pins().iter().any(|sha| !hash_pin(sha))
            || !self.runtime_sha256.contains_key("OpenRGB.exe")
            || self.runtime_sha256.len() > 1024
            || self.runtime_sha256.iter().any(|(name, sha)| {
                name.is_empty()
                    || name.len() > 255
                    || name.ends_with('.')
                    || !name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_.+-".contains(&byte))
                    || !names.insert(name.to_ascii_lowercase())
                    || !hash_pin(sha)
            })
        {
            return Err("Invalid Setup payload pins.".into());
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PendingUpgrade {
    version: u32,
    owner: Option<String>,
    managed: bool,
    recovering_provision: bool,
    setup_sha256: String,
    previous: Option<Payload>,
    target: Payload,
}

fn read_target(image: &Path, expected: &OsStr) -> Result<Payload, String> {
    let expected = expected
        .to_str()
        .filter(|sha| hash_pin(sha))
        .ok_or("Expected the compiled Setup target SHA-256.")?;
    // The candidate inventory is extracted beside the verified Setup policy tool.
    // Hash the bytes we parse, including when Setup runs from a user's temp path.
    let mut bytes = Vec::new();
    File::open(image.with_file_name(TARGET_NAME))
        .and_then(|file| file.take((TARGET_LIMIT + 1) as u64).read_to_end(&mut bytes))
        .map_err(display_error)?;
    let sha256: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if bytes.len() > TARGET_LIMIT || sha256 != expected {
        return Err("Setup target inventory does not match the compiled hash.".into());
    }
    let target: Payload = serde_json::from_slice(&bytes).map_err(display_error)?;
    target.validate()?;
    Ok(target)
}

fn snapshot(install: &Path, payload_files: PayloadFiles) -> Result<Option<Payload>, String> {
    match fs::read_dir(install) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(display_error(error)),
        Ok(mut entries) => {
            if entries.next().transpose().map_err(display_error)?.is_none() {
                return Ok(None);
            }
        }
    }
    let (app_sha256, runtime_sha256) = read_payload(install, payload_files)?;
    let installed = Payload {
        app_sha256,
        install_manifest_sha256: protected_digest(&install.join(APP_FILES[1]))?,
        component_manifest_sha256: protected_digest(&install.join(APP_FILES[2]))?,
        policy_tool_sha256: protected_digest(&install.join(APP_FILES[3]))?,
        legacy_startup_sha256: protected_digest(&install.join(APP_FILES[4]))?,
        runtime_sha256,
    };
    installed.validate()?;
    Ok(Some(installed))
}

fn require_known_pin(
    path: &Path,
    previous: Option<&str>,
    target: Option<&str>,
    finalizing: bool,
) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Err(error) if !finalizing && error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(display_error(error)),
        Ok(_) => {}
    }
    let actual = protected_digest(path)?;
    if target == Some(actual.as_str()) {
        return Ok(true);
    }
    if (!finalizing || target.is_none()) && previous == Some(actual.as_str()) {
        return Ok(false);
    }
    Err(format!(
        "Unexpected bytes in Setup file: {}",
        path.display()
    ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileCheck {
    Recover,
    Finish,
}

#[derive(Default)]
struct PendingFiles {
    obsolete: Vec<PathBuf>,
    interrupted: Vec<PathBuf>,
}

// Inno 6.7.4 creates this temporary name beside the file it is installing.
// A hard termination can leave it behind before the final rename.
fn inno_copy_temp(name: &str) -> bool {
    name.strip_prefix("is-")
        .and_then(|name| name.strip_suffix(".tmp"))
        .is_some_and(|digits| {
            digits.len() == 10
                && digits
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase())
        })
}

fn verify_files(
    install: &Path,
    previous: Option<&Payload>,
    target: &Payload,
    check: FileCheck,
) -> Result<PendingFiles, String> {
    let finalizing = check == FileCheck::Finish;
    let program_files = install.parent().ok_or("Missing Setup install parent.")?;
    for (index, file) in APP_FILES.iter().enumerate() {
        require_known_pin(
            &install.join(file),
            previous.map(|payload| payload.app_pins()[index]),
            Some(target.app_pins()[index]),
            finalizing,
        )?;
    }
    let runtime = install.join(COMPONENT).join("runtime");
    let mut files = PendingFiles::default();
    if !protected_chain(&runtime, program_files, !finalizing)? {
        return Ok(files);
    }
    let entries = fs::read_dir(&runtime).map_err(display_error)?;
    let mut target_count = 0;
    for entry in entries {
        let entry = entry.map_err(display_error)?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or("Unexpected OpenRGB runtime filename.")?;
        let old = previous.and_then(|pin| pin.runtime_sha256.get(name));
        let new = target.runtime_sha256.get(name);
        if old.is_none() && new.is_none() {
            if finalizing || !inno_copy_temp(name) {
                return Err(format!("Unowned OpenRGB runtime entry: {name}"));
            }
            if files.interrupted.len() >= MAX_INTERRUPTED_COPIES || private_entry(&entry.path())? {
                return Err("Unexpected interrupted Setup copy in the OpenRGB runtime.".into());
            }
            files.interrupted.push(entry.path());
            continue;
        }
        if require_known_pin(
            &entry.path(),
            old.map(String::as_str),
            new.map(String::as_str),
            finalizing,
        )? {
            target_count += 1;
        } else if new.is_none() {
            files.obsolete.push(entry.path());
        }
    }
    if finalizing && target_count != target.runtime_sha256.len() {
        return Err("Setup did not install the complete OpenRGB runtime.".into());
    }
    Ok(files)
}

fn preserve_interrupted_runtime(
    recovery: &Path,
    setup_sha256: &str,
    paths: Vec<PathBuf>,
) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    ensure_directory(recovery, "BU")?;
    let output = recovery.join(setup_sha256);
    ensure_directory(&output, "BU")?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(display_error)?
        .as_nanos();
    for path in paths {
        let name = path
            .file_name()
            .and_then(OsStr::to_str)
            .ok_or("Missing Setup copy name.")?;
        if !inno_copy_temp(name) || private_entry(&path)? {
            return Err("Interrupted Setup copy changed before recovery.".into());
        }
        let destination = output.join(format!("{name}.{}.{stamp}.leftover", std::process::id()));
        preserve_interrupted_copy(&path, &destination)?;
    }
    Ok(())
}

pub(super) struct Authority<'a> {
    pub owner: Option<&'a str>,
    pub managed: Option<bool>,
}

pub(super) fn run(
    operation: &OsStr,
    authority: Authority<'_>,
    target_sha256: &OsStr,
    setup_sha256: &OsStr,
    image: &Path,
    install: &Path,
    program_data: &Path,
) -> Result<(), String> {
    let owner = authority.owner;
    let operation = operation
        .to_str()
        .ok_or("Invalid Setup upgrade operation.")?;
    if !matches!(
        operation,
        "--inspect-upgrade" | "--begin-upgrade" | "--finish-upgrade"
    ) {
        return Err("Unknown Setup upgrade operation.".into());
    }
    let target = read_target(image, target_sha256)?;
    let setup_sha256 = setup_sha256
        .to_str()
        .filter(|sha| hash_pin(sha))
        .ok_or("Expected the source Setup SHA-256.")?;
    let root = program_data.join("Prismestra");
    let journal = root.join(JOURNAL_NAME);
    let pending: Option<PendingUpgrade> = if protected_chain(&root, program_data, true)? {
        if !private_entry(&root)? {
            return Err("Expected a protected Prismestra state directory.".into());
        }
        read_json(&journal, JOURNAL_LIMIT)?
    } else {
        None
    };
    let payload_files = if operation == "--finish-upgrade" {
        PayloadFiles::Complete
    } else {
        PayloadFiles::AllowMissing
    };
    let state = upgrade_policy::inspect(
        owner,
        install,
        program_data,
        pending.is_some(),
        payload_files,
    )?;
    let provisioning = state == ManagedState::Provisioning;
    let managed = provisioning || state == ManagedState::Active;
    if authority.managed != (operation != "--inspect-upgrade").then_some(managed) {
        return Err("Setup installation authority changed after inspection.".into());
    }
    if let Some(pending) = &pending {
        if pending.version != 1
            || pending.owner.as_deref() != owner
            || pending.managed != managed
            || pending.target != target
            || pending.setup_sha256 != setup_sha256
        {
            return Err(
                "An interrupted update requires the same Setup and installation owner.".into(),
            );
        }
        if let Some(previous) = &pending.previous {
            previous.validate()?;
        }
    }
    let managed_sid = owner.filter(|_| managed);
    if let (Some(sid), Some(pending)) = (managed_sid, &pending) {
        let (_, policy) = read_policy_state(sid, install, &root.join("Policies").join(sid))?;
        match policy {
            Some(policy)
                if pending.previous.iter().chain([&target]).any(|pin| {
                    pin.app_sha256 == policy.app_sha256
                        && pin.runtime_sha256 == policy.runtime_sha256
                }) => {}
            None if pending.recovering_provision && provisioning => {}
            _ => return Err("The managed policy does not match the pending Setup pins.".into()),
        }
    }
    if operation != "--inspect-upgrade"
        && let Some(sid) = managed_sid
    {
        identity::require_split_session(sid)?;
    }
    if operation == "--finish-upgrade" {
        let pending = pending.ok_or("No matching protected Setup update is staged.")?;
        if let Some(sid) = managed_sid {
            upgrade_policy::quiesce(sid, install)?;
        }
        let files = verify_files(
            install,
            pending.previous.as_ref(),
            &target,
            FileCheck::Finish,
        )?;
        for path in files.obsolete {
            fs::remove_file(path).map_err(display_error)?;
        }
        if snapshot(install, PayloadFiles::Complete)?.as_ref() != Some(&target) {
            return Err("Installed payload does not match the compiled Setup target.".into());
        }
        if let Some(sid) = managed_sid {
            let policy = root.join("Policies").join(sid);
            crate::install::provision(sid, install, program_data, &policy)?;
            if !matches!(
                upgrade_policy::inspect(
                    owner,
                    install,
                    program_data,
                    false,
                    PayloadFiles::Complete
                )?,
                ManagedState::Active
            ) {
                return Err("Setup could not verify the updated managed policy.".into());
            }
        }
        return fs::remove_file(journal).map_err(display_error);
    }
    let mut interrupted = Vec::new();
    if let Some(pending) = pending {
        interrupted = verify_files(
            install,
            pending.previous.as_ref(),
            &target,
            FileCheck::Recover,
        )?
        .interrupted;
    } else {
        let previous = snapshot(install, PayloadFiles::AllowMissing)?;
        if operation == "--begin-upgrade" {
            ensure_directory(&root, "BU")?;
            write_protected(
                &journal,
                &PendingUpgrade {
                    version: 1,
                    owner: owner.map(str::to_owned),
                    managed,
                    recovering_provision: provisioning,
                    setup_sha256: setup_sha256.to_owned(),
                    previous,
                    target,
                },
                "BU",
                JOURNAL_LIMIT,
            )?;
        }
    }
    if operation == "--begin-upgrade" {
        if let Some(sid) = managed_sid {
            upgrade_policy::quiesce(sid, install)?;
        }
        // Only a previously authenticated journal reaches this with temporary
        // files. Keep their bytes outside the installed runtime and its uninstaller.
        preserve_interrupted_runtime(
            &install.with_file_name(RECOVERY_FOLDER),
            setup_sha256,
            interrupted,
        )?;
    }
    if operation == "--inspect-upgrade" {
        println!("{}", if managed { "managed" } else { "ordinary" });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::verify_app_manifest;

    #[test]
    #[ignore = "requires a disposable hosted Windows runner and protected scratch paths"]
    fn hosted_provisioning_fixture_payload_recovery() {
        assert_eq!(
            std::env::var("RUNNER_ENVIRONMENT").as_deref(),
            Ok("github-hosted")
        );
        let scratch = crate::known_folder(&crate::FOLDERID_ProgramData)
            .unwrap()
            .join(format!("Prismestra-Update-Fixture-{}", std::process::id()));
        assert!(!scratch.exists());
        ensure_directory(&scratch, "BU").unwrap();
        let test = || -> Result<(), String> {
            for name in ["components", COMPONENT, "components/openrgb/runtime"] {
                ensure_directory(&scratch.join(name), "BU")?;
            }
            let runtime = scratch.join("components/openrgb/runtime");
            let write = |path: &Path, value: &str| {
                write_protected(path, &value, "BU", 4096)?;
                protected_digest(path)
            };
            let app_sha256 = write(&scratch.join(APP_FILES[0]), "app")?;
            let policy_path = scratch.join(APP_FILES[3]);
            let policy_tool_sha256 = write(&policy_path, "old policy tool")?;
            let legacy_startup_sha256 = write(&scratch.join(APP_FILES[4]), "legacy startup")?;
            let engine = write(&runtime.join("OpenRGB.exe"), "engine")?;
            let retired_path = runtime.join("retired.dll");
            let retired = write(&retired_path, "retired")?;
            let app_manifest = scratch.join(APP_FILES[1]);
            write_protected(
                &app_manifest,
                &serde_json::json!({
                    "version": 1, "product": "Prismestra", "app_sha256": app_sha256,
                    "backend": { "sha256": engine },
                }),
                "BU",
                4096,
            )?;
            let component_manifest = scratch.join(APP_FILES[2]);
            write_protected(
                &component_manifest,
                &serde_json::json!({
                    "version": 1, "scope": "packaging_only", "engine_sha256": engine,
                    "files": [
                        { "path": "runtime/OpenRGB.exe", "sha256": engine },
                        { "path": "runtime/retired.dll", "sha256": retired },
                    ],
                }),
                "BU",
                4096,
            )?;
            let install_manifest_sha256 = protected_digest(&app_manifest)?;
            let component_manifest_sha256 = protected_digest(&component_manifest)?;
            let previous = Payload {
                app_sha256: app_sha256.clone(),
                install_manifest_sha256: install_manifest_sha256.clone(),
                component_manifest_sha256: component_manifest_sha256.clone(),
                policy_tool_sha256,
                legacy_startup_sha256: legacy_startup_sha256.clone(),
                runtime_sha256: BTreeMap::from([
                    ("OpenRGB.exe".into(), engine.clone()),
                    ("retired.dll".into(), retired),
                ]),
            };

            assert_eq!(
                snapshot(&scratch, PayloadFiles::Complete)?.as_ref(),
                Some(&previous)
            );
            let app_path = scratch.join(APP_FILES[0]);
            fs::remove_file(&app_path).map_err(display_error)?;
            assert_eq!(
                snapshot(&scratch, PayloadFiles::AllowMissing)?.as_ref(),
                Some(&previous),
                "repair must retain the missing app's original pin"
            );
            verify_app_manifest(&scratch, PayloadFiles::AllowMissing)?;
            assert!(snapshot(&scratch, PayloadFiles::Complete).is_err());
            write(&app_path, "wrong app")?;
            assert!(snapshot(&scratch, PayloadFiles::AllowMissing).is_err());
            assert!(verify_app_manifest(&scratch, PayloadFiles::AllowMissing).is_err());
            fs::remove_file(&app_path).map_err(display_error)?;
            ensure_directory(&app_path, "BU")?;
            assert!(verify_app_manifest(&scratch, PayloadFiles::AllowMissing).is_err());
            fs::remove_dir(&app_path).map_err(display_error)?;
            fs::rename(&app_manifest, scratch.join("install-manifest.backup"))
                .map_err(display_error)?;
            assert!(verify_app_manifest(&scratch, PayloadFiles::AllowMissing).is_err());
            fs::rename(scratch.join("install-manifest.backup"), &app_manifest)
                .map_err(display_error)?;
            write(&app_path, "app")?;
            fs::remove_file(&retired_path).map_err(display_error)?;
            assert_eq!(
                snapshot(&scratch, PayloadFiles::AllowMissing)?.as_ref(),
                Some(&previous),
                "repair must retain the missing leaf's original pin"
            );
            assert!(snapshot(&scratch, PayloadFiles::Complete).is_err());
            let foreign_path = runtime.join("foreign.dll");
            let foreign = write(&foreign_path, "foreign")?;
            assert!(snapshot(&scratch, PayloadFiles::AllowMissing).is_err());
            assert_eq!(protected_digest(&foreign_path)?, foreign);
            fs::remove_file(&foreign_path).map_err(display_error)?;
            write(&retired_path, "different bytes")?;
            assert!(snapshot(&scratch, PayloadFiles::AllowMissing).is_err());
            write(&retired_path, "retired")?;
            let copied = runtime.join("is-0123AB4XYZ.tmp");
            let copied_hash = write(&copied, "partial Inno file")?;
            assert!(snapshot(&scratch, PayloadFiles::AllowMissing).is_err());
            fs::remove_file(&policy_path).map_err(display_error)?;
            assert!(snapshot(&scratch, PayloadFiles::AllowMissing).is_err());

            let new_policy = write(&policy_path, "new policy tool")?;
            let target = Payload {
                app_sha256,
                install_manifest_sha256,
                component_manifest_sha256,
                policy_tool_sha256: new_policy,
                legacy_startup_sha256,
                runtime_sha256: BTreeMap::from([("OpenRGB.exe".into(), engine)]),
            };
            fs::remove_file(&policy_path).map_err(display_error)?;
            verify_files(&scratch, Some(&previous), &target, FileCheck::Recover)?;
            assert!(verify_files(&scratch, Some(&previous), &target, FileCheck::Finish).is_err());
            write(&policy_path, "old policy tool")?;
            assert!(verify_files(&scratch, Some(&previous), &target, FileCheck::Finish).is_err());
            write(&policy_path, "new policy tool")?;
            assert!(verify_files(&scratch, Some(&previous), &target, FileCheck::Finish).is_err());
            let other = runtime.join("is-9123ab4xyz.tmp");
            write(&other, "not an Inno copy")?;
            assert!(verify_files(&scratch, Some(&previous), &target, FileCheck::Recover).is_err());
            assert_eq!(protected_digest(&copied)?, copied_hash);
            fs::remove_file(&other).map_err(display_error)?;
            let recovery = scratch.join("recovery");
            let setup_sha256 = "a".repeat(64);
            let files = verify_files(&scratch, Some(&previous), &target, FileCheck::Recover)?;
            assert_eq!(files.interrupted, std::slice::from_ref(&copied));
            preserve_interrupted_runtime(&recovery, &setup_sha256, files.interrupted)?;
            assert!(!copied.exists());
            let preserved = fs::read_dir(recovery.join(&setup_sha256))
                .map_err(display_error)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(display_error)?;
            assert_eq!(preserved.len(), 1);
            assert_eq!(protected_digest(&preserved[0].path())?, copied_hash);
            assert_eq!(
                verify_files(&scratch, Some(&previous), &target, FileCheck::Finish)?.obsolete,
                std::slice::from_ref(&retired_path)
            );
            write(&retired_path, "foreign bytes")?;
            assert!(verify_files(&scratch, Some(&previous), &target, FileCheck::Finish).is_err());
            assert!(retired_path.is_file());
            Ok(())
        };
        let result = test();
        fs::remove_dir_all(&scratch).unwrap();
        result.unwrap();
    }
}
