# Windows installer

Download Setup from [Get Windows Setup](https://376east.github.io/prismestra/?download=1). It requires Windows 10 version 1903 (build 18362) or later, or Windows 11, on x64. If the download does not start, choose `Prismestra-Setup-…-x64.exe` from [all release files](https://github.com/376east/prismestra/releases/latest). If you have an older Preview installed, run the current Setup over it to switch to the stable channel. Device support depends on the model and firmware. See the [compatibility guide](compatibility.md).

## Install and use

Run Setup from your ordinary Windows account and approve Windows elevation for installation. Setup places protected application files under Program Files and adds a Start-menu entry and Windows uninstall registration. The sign-in startup option registers a task for the ordinary account that opened Setup, including when a different administrator approves elevation. The task starts the resident with ordinary user privileges. Closing the editor keeps the saved scene running. The first resident launch restores a verified existing Prismestra profile, or discovers supported local devices and saves a working scene and initial map automatically. Subsequent sign-ins restore saved outputs and run a bounded discovery pass for additional supported devices. Existing device placement and disabled outputs are preserved.

Updates and repairs keep the current sign-in startup setting by default. Choose **Turn on sign-in startup for this account** or **Turn off sign-in startup for this account** to change it. For an unattended update, use `/MERGETASKS=autostart` to turn it on or `/MERGETASKS=disableautostart` to turn it off. Setup applies the change only for the verified ordinary account that opened it.

Choose **Check for updates…** in the notification area to see the installed version and check the official Windows releases. Stable builds check for newer Stable releases. Builds with channel migration support check for a newer Preview first and then offer a newer Stable if none is available. If an older Preview never offers Stable, download the current Setup from the site and install it once. After confirmation, Prismestra opens the release notes in your browser so you can download and run Setup. Portable and development builds without a known Setup version show their build version and skip the check.

Installed sessions check release metadata in the background about once a day. The first check begins at least five minutes after startup, and a failed request retries after an hour. The tray menu shows a newer release from the same channel, including after a restart. Clear **Check for updates automatically** in the tray menu to turn background checks off. Prismestra saves this setting and the last successful background check in the Windows user's state directory.

Compatible existing runtimes are reused. The current build needs Visual C++ 14.51.36247.0 or newer and WebView2 105 or newer; the bundled installers can update an older installation. When Windows requests a restart, Setup saves the verified portable source location but does not launch the application or retire prior portable startup tasks. After the restart, the selected sign-in startup launches the app and can import that source; otherwise open it from the Start menu. Rerun Setup after restarting to finish verified retirement of prior portable startup tasks.

The default Setup downloads Microsoft WebView2 only if the required runtime is missing. Offline Setup is available in the release assets and includes the full WebView2 Runtime. For unattended installation, run Setup with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART` and use `/LOG="path"` to save the installation log. Setup checks and installs prerequisites under the same rules in both modes. Review the [Microsoft WebView2 Runtime terms](https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download-section) before deploying.

Each Windows account stores its own scenes, local bindings, assets and editor state under `%LOCALAPPDATA%/Prismestra`. An update replaces application files and the private backend while preserving that data. Setup checks that the required runtimes are ready before asking a running resident to exit normally. It respects unsaved changes. Finish those changes if Setup asks you to close the app.

Uninstall through Windows Settings. It removes the application, its managed backend task and its verified installed sign-in tasks, including tasks for accounts that are signed out. It also clears matching legacy Run values in loaded user profiles. On update, explicitly choosing a new sign-in preference lets Setup clear the original account's exact legacy Run value after applying that choice. Legacy values in unloaded profiles still require separate cleanup. Saved user data remains available for reinstallation. Shared Visual C++, WebView2 and PawnIO installations remain available to other programs. Setup never stops FanControl or other vendor software.

An unambiguous same-user running portable Prismestra session can supply its saved profile, local bindings, media and sensor sources. The new app asks only that verified Prismestra session to exit normally and waits for its owned backend before activating the migrated scene. Unsaved edits can block this handover. Other RGB applications and their profiles are not imported or stopped. Ambiguous profiles are preserved rather than selected arbitrarily.

During the existing installation elevation, Setup can also recognize the pinned legacy Prismestra launcher in that same user's logon tasks. It passes the verified source to an ordinary-user profile preparation step, confirms that exact source was imported, and only then disables those old future triggers. The new startup preference must have been saved successfully first. Running tasks are not stopped; their definitions and access controls are retained in a protected rollback record. Unknown launchers, ambiguous sources and different administrator credentials leave previous entries unchanged and are reported in the Setup log.

## Automatic setup scope

The built-in first map uses physical Direct-capable controllers reported by the owned OpenRGB backend, positively identified TT LCD interfaces and compatible Surplife E1 controllers that confirm their actual pixel capacity. BLE discovery first requires a precise advertisement signature and then a read-only capability query; a Bluetooth name alone never enables a new protocol. A fresh LCD gets the bundled [Animated Kaleidoscope GIF by Tim Kloske](../resources/lcd/README.md). Migration preserves selected media and sensor mappings. Available temperature providers are not invented.

The initial map preserves LED order and native controller geometry, with separate tiles for devices. Software cannot infer where a strip runs around a room: move tiles to match the installation. Scans are finite and repeated during startup to allow late devices to appear; a temporarily unavailable path does not permanently close discovery. Stop/Exit cancels the scan, and manual editing takes precedence over a pending automatic result.

Unknown serial adapters, unconfirmed LED counts, unsupported firmware and Home Assistant authentication still need explicit setup. WLED and Home Assistant retain their existing network setup paths. Automatic setup is not a promise to control every USB, BLE or network device. If Windows cannot enumerate a USB device, the app cannot repair its cable, power or firmware.

Profile and local binding updates use a paired recovery journal. Interrupted known writes can complete on restart; a conflicting journal is preserved separately without replacing subsequent user edits or preventing the editor from opening.

## Bundled components and permissions

- Prismestra's Rust application and local WebView2 editor.
- A private, pinned OpenRGB-derived headless backend, with matching sources, patch, licenses and build recipes. It is not an independently installed OpenRGB GUI and has no second tray icon.
- The offline x64 Visual C++ installer and the Microsoft WebView2 bootstrapper, used only when the required runtime is missing. Offline Setup bundles the standalone WebView2 installer. [WebView2 distribution options](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution).
- The official signed [PawnIO](https://pawnio.eu/) installer for supported low-level PC lighting, selected by default and optional in Setup. Installing it does not guarantee a particular RAM/controller model is supported. The driver is shared; Prismestra does not remove it on uninstall.

The private backend uses loopback port 17422 rather than OpenRGB’s usual 6742, so a separate installation can keep its SDK listener. The editor discovers through the configured managed endpoint when no custom address is entered. A collision still fails safely instead of stopping another program.

The editor runs without administrator privileges. For the installing user's own split-token administrator account, Setup can register a fixed on-demand elevated backend task when PawnIO is available. The task uses protected machine policy and immutable binaries; its SDK accepts bounded lighting commands and excludes cooling, profiles, plugins and settings. The task cannot elevate arbitrary user-selected executables or configuration paths. Over-the-shoulder administrator credentials do not grant that elevated task to a different standard account. That account can still use ordinary USB/BLE/network paths; some RAM/SMBus devices require administrator-authorized access. See [managed backend](managed-openrgb.md).

This installer does not import another RGB application's scene or take ownership of all discovered hardware. Multiple writers can still conflict on the same lighting controller. Support for additional models requires compatible protocols and independent hardware validation.

## Build and verification

Maintained sources: [`scripts/package_installer.py`](../scripts/package_installer.py), [`scripts/installer`](../scripts/installer), and the protected task provisioner. Prerequisite downloads are locked by size, SHA-256, official origin and Authenticode publisher in `prerequisites.lock.json`. Build dependencies are not installed on the end user's machine.

Use a clean committed checkout, build its app/source release with `scripts/package_release.py`, verify/package the matching PC component, then stage and compile with:

```powershell
python scripts/package_installer.py --app-exe APP_EXE --app-sha256 APP_SHA256 --component-zip COMPONENT_ZIP --component-sha256 COMPONENT_SHA256 --expected-commit COMMIT --version VERSION --output NEW_OUTPUT_DIRECTORY --release-dir APPLICATION_NOTICE_DIRECTORY --prerequisite-lock scripts/installer/prerequisites.lock.json --prerequisite-dir VERIFIED_OFFLINE_DOWNLOADS --iscc ISCC_EXE
```

`--test-namespace GUID` creates a separately named lifecycle fixture without drivers, prerequisites or elevated tasks. `test_lifecycle.ps1` distinguishes ordinary interactive startup/live-drain checks from elevated disposable-runner file/repair/upgrade/uninstall checks. Those are different gates. Published release notes record actual results; software fixtures do not certify untested hardware or a cold boot on every Windows version.

### Upgrade recovery

The Setup source checks the installed policy, task, and OpenRGB pins before closing an existing session. A managed update requires the installed owner's ordinary session and the same elevated account. Setup records the exact installer and old and new payload pins before it pauses the owned task and replaces files. The task stays unavailable until its new policy and payload are verified.

Rerunning Setup can restore a missing pinned OpenRGB runtime file from the package. Initial inspection still requires protected manifests, directories and Setup helpers, and checks each existing runtime file against its pin. Setup verifies the full target payload before completion.

If an update stops during replacement or policy publication, rerun the same Setup file. Setup verifies which installed files already match and removes a retired runtime file only if its bytes match the original manifest. After a hard interruption, the matching Setup preserves protected Inno temporary copies from the OpenRGB runtime in `Program Files/Prismestra-Setup-Recovery/<Setup-SHA-256>` before copying again. Completion verifies both native Setup helpers as well as the application and runtime. The managed task must allow on-demand start. A requested prerequisite restart is reported after completion. An unfinished update returns its own failure code and leaves a repair record. [Inno file extraction](https://github.com/jrsoftware/issrc/blob/is-6_7_4/Projects/Src/Setup.Install.pas#L1056-L1075)

### Windows Actions candidates and releases

Pull requests and pushes to `master` run quick checks. For an internal candidate, open the [CI workflow](https://github.com/376east/prismestra/actions/workflows/windows.yml), select **Run workflow** on `master` and choose `validation=setup`. Leave `installer_version` at `auto` to use revision one above the current Stable Setup. To validate the next Stable version, enter its four-part version with a final `.0`. Confirm that the run SHA matches the intended commit. The validation run retains the tested candidate after the full software checks and Windows lifecycle matrix pass.

Stable promotion uses the retained `.0` candidate from the exact `master` commit with successful push CI. The protected `stable-release` environment supplies `STABLE_PROMOTION_RECORD`. The record binds the candidate, the approved acceptance receipts and the exact annotated tag object. Before switching over, configure the environment with **Selected branches and tags** and use a tag pattern within `v*`. The workflow checks that all deployment policies are tag patterns starting with `v` before the publication job can load the protected record. Cover the same tag namespace in the repository rulesets, for example `refs/tags/v*`. Use separate rulesets for tag creation and for tag updates and deletions so the creation operator's bypass applies only to creation. Store the promotion record and optional reserve secret only in `stable-release`. The operator checks the intended commit, rulesets and protected record before pushing the tag. Earlier commits retain their earlier tag workflows, so these tag rules also apply to archived commits.

CI queues publication and Pages deployment in one group. During publication, make draft and asset changes through this workflow only. Promotion checks the live tag, its ancestry, exact master push CI, current upgrade baseline and acceptance before continuing a draft. It stages both tested Setup variants and the corresponding source ZIP. Before marking the release as Latest, it checks every uploaded digest and both Setup hashes advertised in the release notes. A rerun for an already published release verifies its recorded provenance and assets. Pages reconciles the actual Latest release.

The package job uses a native x64 Windows runner with Visual Studio 2022 and pinned Rust, Inno and OpenRGB build inputs. It verifies the complete OpenRGB package before reuse. A cache miss or rejected package triggers a build from pinned inputs, including backend inventory and parent-lease checks with hardware detection disabled. For a hosted Setup run, CI also checks the staged application against both installer manifests and runs its Win32 software stand. The stand uses synthetic outputs and records a text result without taking screenshots.

The prerequisite URLs are checked against `prerequisites.lock.json`. If the Microsoft URLs change bytes, approved HTTPS mirrors of the exact files can be configured with `PRISMESTRA_VC_REDIST_X64_URL` and `PRISMESTRA_WEBVIEW2_X64_URL`. Size, SHA-256 and the packager's Authenticode checks still apply.

The run stores both compiled installers, their manifests, the source companion and checksums as an Actions artifact. Separate artifacts contain synthetic repair and upgrade inputs and lifecycle evidence. The offline-payload job runs Offline Setup and the fresh-account job runs the default Setup. Both verify the exact SHA-256 of the chosen installer on separate disposable runners. An Offline Setup run that requests a restart retains its report as incomplete and blocks candidate retention. The fresh-account job exercises the installed startup policy helper for a disposable ordinary account and checks removal by the candidate uninstaller while that profile is unloaded. Setup itself runs under the elevated CI account. Interactive UAC, Windows sign-in or reboot, missing runtimes, optional driver provisioning and physical devices require separate acceptance.

To reproduce the unmigrated Run case, dispatch `validation=setup` with `signed_out_uninstall=true`. That diagnostic verifies that its disposable profile is unloaded before and immediately after running the installed uninstaller from another account. It records the candidate payload hashes and checks the legacy startup value, an independent Run entry and the saved profile and binding hashes on the next target logon. The job retains the diagnostic `signed-out-uninstall.json` even if the startup value survives. Client acceptance requires its own trial.

The stable-upgrade job starts from the pinned installer for the last published Stable release. It writes a synthetic per-user profile and locks the installed manifest while running the exact Light candidate. The job checks the sharing violation and the protected update record, then adds a protected synthetic Inno copy left in the runtime folder. The matching Offline build must refuse the interrupted Light update and keep the copy in place. The same Light EXE must finish the update and preserve the copy outside the runtime with the original SHA-256. It then removes a pinned OpenRGB runtime DLL from the completed installation and verifies that the same Light EXE restores its exact bytes. Before uninstall, it registers a disabled task with the expected name and a foreign action. The candidate must refuse it during update inspection and leave the task, policy and sampled payload unchanged. The job checks both manifests, installed hashes and preserved data under the runner account. The synthetic repair, upgrade and downgrade cases use a separate AppId. After publishing a new Stable release, update `scripts/installer/stable-upgrade-baseline.lock.json` to its exact installer before building the next candidate.

Only after all required hosted jobs pass does the run retain the tested bytes. A Setup dispatch from `refs/heads/master` with an explicit Stable version ending in `.0` retains `prismestra-promotion-candidate-<attempt>-<version>` and reports the SHA-256 of `SHA256SUMS.txt`. Other validation builds retain `prismestra-verified-candidate-<attempt>`.

Record the commit, workflow and run IDs, run attempt, artifact ID, GitHub archive digest, installer version and checksum-file digest. [The candidate verifier](../scripts/installer/verify_promotion_candidate.ps1) checks that each required job actually started in that attempt, including the staged editor self-test, Offline Setup lifecycle, Stable recovery and runtime repair, byte verification and artifact upload. Use **Re-run all jobs** when retrying a promotion candidate. The retained archive includes `build-receipt.json` with the Windows toolchain, build inputs and output hashes. The verifier checks that the build receipt matches the candidate's commit, installer version and exact files, then records its SHA-256 in the promotion receipt. Keep the original archive, extracted files and receipts together before the artifact expires. The receipt establishes hosted provenance and byte identity. The client Windows and physical acceptance receipts attach to the same candidate. A newly compiled or signed EXE requires its own installation checks.

The [promotion record validator](../scripts/installer/verify_promotion_record.ps1) defines the required scenario IDs and evidence fields. Freeze the matrix before packaging. Record Windows 10 build 18362 and Windows 11 build 22000 for the clean installation matrix.

For clean installations and upgrade scenarios, record the final Setup exit code in `setup_exit_code` and whether any Setup attempt requested a restart in `reboot_required`. If a restart was requested, finish the checks after reboot and sign-in. Record exit code 7 for the expected refusal when Light Setup cannot download WebView2. [Inno Setup exit codes](https://jrsoftware.org/inno-setup/documentation/topic_setupexitcodes.htm)

### Clean client installation

Use the same candidate and a separately prepared clean client for each of the four scenarios on both base builds. The collector checks client Windows x64, an ordinary interactive account and the observed runtime states. A stale or broken runtime fails preflight. Windows 11 normally includes WebView2, so verify that the prepared image actually meets any missing-runtime scenario before running it. [Microsoft WebView2 Runtime distribution](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/evergreen-vs-fixed-version)

Start the egress measurement at the stand boundary before Setup. It must cover the elevated installer and Windows update services for the full run. Collect the UAC observation when Setup requests credentials. Run the collector from non-elevated x64 PowerShell in the signed-in test account. Setup opens normally and records its own exit and log. Keep the optional startup, launch and driver tasks clear in the clean-install cases. The collector checks the test account for both a legacy startup entry and a managed sign-in task before and after Setup.

```powershell
$test = @{
    Scenario = 'windows-11-offline-clean-no-egress'
    CandidateDirectory = '.local/release/candidate'
    CandidateReceipt = '.local/release/promotion-candidate-receipt.json'
    EvidenceDirectory = '.local/release/trials/windows-11-offline-clean-no-egress'
}
./scripts/installer/test_client_setup.ps1 @test
```

The trial directory contains the initial state, actual Setup exit, and log. Keep those files alongside the original network measurement. Write a witness JSON object with integer `schema: 1`, the `trial_id` and `setup_sha256` from the trial, the observed `elevation` (`alternate-account` for the standard-user case), the observed `egress` (`allowed` or `blocked`), the measurement's UTC `started_at` and `finished_at`, and its lowercase `measurement_sha256`. Use the measured time range and state from the stand record. The original measurement and witness stay local.

For a successful install, open Prismestra from Start in the original user session after Setup has exited. If Setup requested a restart, restart first and sign in as the same ordinary user. For the expected network refusal, close Setup on the preparation error and complete the observation without a restart.

```powershell
$witness = '.local/release/trials/network-witness.json'
$measurement = '.local/release/trials/egress-observation.txt'
./scripts/installer/test_client_setup.ps1 @test -Complete -WitnessPath $witness -NetworkMeasurement $measurement
```

After the collector emits the completed `<scenario>.json`, keep the trial directory and copy that report into the promotion input directory. Draft preparation and sealing recheck the before and after observations, actual Setup result and witness in the report. If a completed report predates the witness section, keep that report in the evidence archive and run `-Complete` again with the original trial, witness and measurement. Required Windows client flows and physical outputs have their own observations. Run JSON and ZIP import in both the Win32 and WebView2 editors and check that output changes only after Apply. Confirm layout changes for OpenRGB, WLED and Surplife. Verify that renaming keeps frames advancing, a route change keeps other outputs running, and an invalid OpenRGB controller description leaves a healthy controller recoverable.

### Uninstall with the startup owner signed out

For the installed task, run the exact candidate Setup from a dedicated standard account and approve elevation with another administrator. Enable **Start Prismestra when I sign in**. Check that the task names the original account in both the principal and the logon trigger, uses ordinary privileges, and starts the protected `Prismestra.exe` with `--installed --autostart`. Observe an actual sign-in and verify the resident's process identity and saved scene. Before signing out, save the profile and local bindings and add a separately named, inert binary Run value. Verify the task is gone after uninstall from the other account and before the original account signs in again. Confirm the saved files and independent Run value still match their original hashes.

Keep the unmigrated Run trial separate. Start with a verified older Prismestra Run value that names the installed executable with `--installed --autostart`. Add a separately named, inert binary Run value and hash its registry value kind and bytes together. Record the hashes of the saved profile and local bindings. Use a separate account to initiate uninstall and record the effective elevated account.

Sign out the target account. Hold exclusive control of its credentials for the trial, with automatic and scheduled target logons disabled. Have an independent observer record the controlled interval from the pre-uninstall check through the immediate post-uninstall check. At both checks, confirm that `Win32_UserProfile.Loaded` is false and both the SID and SID-with-`_Classes` keys are absent in `HKEY_USERS`. Before uninstall, hash the registered uninstaller and the actual installed manifest, app and OpenRGB executable. Run the registered uninstaller and record its exit code. Verify that the app and its uninstall registration have disappeared before signing back in as the target. Then check that the Prismestra Run value has disappeared and both saved files and the independent Run value retain their original hashes.

Keep the private observation trace and the original trial report together. Put `uninstall_observations` beside `receipt` in the original report. Use lowercase SHA-256 and the same trial-local salt for all account identifiers. Keep raw SIDs and paths in the private trace.

| Object | Required observations |
| --- | --- |
| `before` | `account_sha256`, `owned_startup_present` and `unrelated_startup_present` as true, plus `unrelated_startup_sha256`, `profile_sha256` and `bindings_sha256` |
| `unloaded_before`, `unloaded_after` | `account_sha256` and false for `loaded`, `hku_sid_present` and `hku_classes_present` |
| `signed_out_window` | `account_sha256`, `method` set to `controlled-account`, observed UTC `started_at` and `finished_at`, `target_logon_observed` as false and `evidence_sha256` of the original trace |
| `uninstaller` | `initiating_account_sha256`, `effective_account_sha256`, the uninstaller's `sha256`, `manifest_sha256`, `app_sha256`, `backend_sha256` and integer `exit_code` of 0 |
| `after` | `account_sha256`, `startup_name_present` as false, `unrelated_startup_present`, `app_removed` and `registration_removed` as true, plus the three preserved hashes from `before` |

### Prepare the promotion record

Keep one original JSON report per scenario in a local evidence directory. Name the file `<scenario>.json` and include integer `schema: 1` and a `receipt` object with the scenario, observed candidate hashes, conditions, result and timestamps required by the validator. The builder computes `evidence_sha256` from the exact report bytes. Keep the collector's `observations` object intact for the eight clean-install reports. Other reports can use `observations` for additional measurements. The six physical reports also require the [typed physical observations](openrgb-component-verification.md#required-release-observations). The protected record includes normalized receipts, applicable typed observations and each original report's digest. Receipt validity is capped at 30 days from the test.

For `upgrade-incomplete-intent`, record `interrupted-intent-reconciled-and-install-verified` after the intent has been reconciled and the installed files, policy and task are verified. For `upgrade-task-failure`, record `task-failed-then-retry-verified` after observing the injected failure and verifying the installation after retry. Record the final successful Setup exit code and any required restart for both. For `uninstall-other-profile`, record `original_account` for the account starting uninstall and `effective_uninstaller_account` for the elevated uninstaller process. Both must be `different-user` relative to the signed-out target. Record `same-account` or `alternate-account` for the elevation actually used. Verify removal of the exact Prismestra startup entry and preservation of unrelated entries and user data.

Use the candidate verifier to acquire the higher-version recovery build from GitHub Actions. Supply the exact workflow, branch, run, attempt, artifact and digests from the recovery build. The verifier downloads `candidate.zip`, extracts both installers under `candidate` and writes `recovery-setup-receipt.json` with the Light Setup hashes and the authenticated artifact pins.

```powershell
./scripts/installer/verify_promotion_candidate.ps1 -ForRecovery -HeadBranch $recoveryBranch `
    -WorkflowId $windowsWorkflowId -RunId $recoveryRunId -RunAttempt $recoveryAttempt `
    -ArtifactId $recoveryArtifactId -ArtifactSha256 $recoveryArtifactSha256 `
    -Commit $recoveryCommit -InstallerVersion $recoveryVersion -SumsSha256 $recoverySumsSha256 `
    -OutputDirectory '.local/release/recovery'
```

The higher Light Setup must have a different hash from both candidate installers. Use the Light EXE from the verified recovery ZIP to upgrade the exact release candidate with an existing managed installation and sign-in task. Run it from the installed owner's ordinary session and approve elevation with that same account.

Capture each state from an elevated PowerShell 7.4 session of the installed owner. Use the retained archive and pins of the installed Light build. Start with the exact candidate installed and both managed tasks enabled.

```powershell
$trial = '.local/release/recovery-trial'
$null = New-Item -ItemType Directory -Path $trial
$trialSalt = [guid]::NewGuid()
$trialSalt.ToString('D') | Set-Content (Join-Path $trial 'salt.txt')
$candidate = Get-Content '.local/release/promotion-candidate-receipt.json' -Raw | ConvertFrom-Json
./scripts/installer/capture_recovery_setup.ps1 -Phase Before -TrialSalt $trialSalt `
    -CandidateArchive '.local/release/candidate.zip' -ArtifactSha256 $candidate.artifact_sha256 `
    -Commit $candidate.commit -InstallerVersion $candidate.installer_version -SumsSha256 $candidate.sums_sha256 |
    Set-Content (Join-Path $trial 'before.json')
```

Run the higher Light Setup from the owner's ordinary session and observe the same-account UAC approval. After Setup and any required restart, reopen the release checkout in the owner's elevated session and capture the recovery installation with the saved trial salt.

```powershell
$trial = '.local/release/recovery-trial'
$trialSalt = [guid](Get-Content (Join-Path $trial 'salt.txt') -Raw).Trim()
$before = Get-Content (Join-Path $trial 'before.json') -Raw | ConvertFrom-Json -AsHashtable
$recovery = Get-Content '.local/release/recovery/recovery-setup-receipt.json' -Raw | ConvertFrom-Json
$after = ./scripts/installer/capture_recovery_setup.ps1 -Phase After -TrialSalt $trialSalt `
    -CandidateArchive '.local/release/recovery/candidate.zip' -ArtifactSha256 $recovery.artifact_sha256 `
    -Commit $recovery.commit -InstallerVersion $recovery.installer_version -SumsSha256 $recovery.sums_sha256 |
    ConvertFrom-Json -AsHashtable
$recoveryObservations = [ordered]@{ before = $before; after = $after }
```

Put `$recoveryObservations` in `recovery_observations` beside `receipt` in `recovery-upgrade-compatible.json`. Retain the observed Setup launch, UAC and restart evidence with the original trial. The read-only capture measures the following fields.

| Fields | What to record |
| --- | --- |
| `setup_sha256`, `manifest_sha256`, `app_sha256`, `backend_sha256` | Hashes of the Setup used and the observed installed files. The first set must match the release candidate and the second must match the pinned recovery build. |
| `profile_sha256`, `bindings_sha256` | Hashes of the saved profile and local bindings before and after recovery. |
| `policy_owner_sha256`, `task_authority_sha256` | Hash the canonical policy owner SID with a trial-local salt. Hash an ordered record of the verified managed backend and ordinary sign-in tasks. Include each exact task name, principal SID, logon type, privilege level, trigger, executable, arguments and access rules. Use the same representation in both captures and keep raw identifiers and paths in the private trace. |
| `policy_app_sha256`, `policy_backend_sha256` | App and OpenRGB hashes read back from the installed policy. They must match the files at each capture. |
| `payload_verified`, `tasks_enabled` | Record JSON `true` after verifying the installed manifest and its protected payload, and after independently verifying that both expected tasks are enabled. |

In `after`, also copy `manifest_commit` and `manifest_installer_version` from the installed recovery manifest. They must match the recovery build's pins, and the installed manifest hash must differ from the candidate's. Keep the recovery ZIP, the original build pins and the private observation trace with the protected evidence.

Build and review the draft record before creating the annotated tag. Run these commands from the release checkout in PowerShell with authenticated GitHub CLI access. Supply the UTC timestamps recorded when the matrix was frozen and when the original results were approved. The builder rechecks the recovery artifact's run, attempt and digest through GitHub and verifies both retained ZIPs against the recorded hashes.

```powershell
$release = @{
    Tag = 'v0.2.2'
    CandidateReceipt = '.local/release/promotion-candidate-receipt.json'
    CandidateArchive = '.local/release/candidate.zip'
    RecoverySetupRecord = '.local/release/recovery/recovery-setup-receipt.json'
    RecoveryArchive = '.local/release/recovery/candidate.zip'
    ReportsDirectory = '.local/release/reports'
    MatrixFrozenAt = $matrixFrozenAt
    ApprovedAt = $approvedAt
}
./scripts/installer/prepare_promotion_record.ps1 @release -OutputFile .local/release/approved-draft.json
```

When approving the draft, record its SHA-256 alongside the approval. Put that digest in the annotated tag after approval. Sealing checks the tag and the saved digest, re-reads the original reports, compares the draft byte for byte and verifies both reserve files again. The approved draft retains the recovery provenance checked during preparation, including if GitHub has since removed the artifact.

```powershell
$commit = git rev-parse HEAD
git tag -a $release.Tag -m "Prismestra $($release.Tag)" `
    -m "Prismestra-Promotion-Draft-SHA256: $approvedDraftSha256" $commit

./scripts/installer/prepare_promotion_record.ps1 @release -UseLocalTag `
    -ApprovedDraft .local/release/approved-draft.json -ApprovedDraftSha256 $approvedDraftSha256 `
    -OutputFile .local/release/stable-promotion-record.json
```

Use the sealed file for `STABLE_PROMOTION_RECORD`. Keep the original reports and approved draft in the local evidence archive. The release workflow reads the exact live tag annotation and compares its pin with the approved draft embedded in the sealed record before retrieving candidate bytes. If those approved files are lost after tagging, select a new release version.

If GitHub's retained artifact expires before publication, store a direct HTTPS link to the exact original candidate ZIP in the protected `STABLE_RESERVE_ARCHIVE_URL` environment secret. The link must serve the ZIP without redirects. Dispatch **Promote Stable Setup** on the same annotated tag with **Recover a pending release from the protected exact ZIP reserve** enabled. The job checks the protected record and live tag before downloading, then verifies the stored archive digest before extraction. A pending release still requires current acceptance for the exact files. Publication checks the resulting GitHub release ID, tag, notes and asset digests before reporting success. The draft and publication response must link directly to the verified Light and Offline files. After deployment, Pages verifies the Light Setup URL served by both the homepage and device lookup against the same Latest snapshot.

A workflow rerun reads the promotion record currently stored in the environment. To check an older published release after that record has advanced, use the original sealed record for the older tag and authenticated GitHub read access. Run this from a checkout containing the promotion tools:

```powershell
$archiveRecord = '.local/release/archived/stable-promotion-record.json'
$releaseRecord = Get-Content -LiteralPath $archiveRecord -Raw | ConvertFrom-Json
./scripts/installer/publish_promoted_candidate.ps1 -VerifyExisting `
    -PromotionRecordPath $archiveRecord -Tag $releaseRecord.tag `
    -Commit $releaseRecord.candidate.commit -TagObject $releaseRecord.tag_object `
    -OutputDirectory (Join-Path ([IO.Path]::GetTempPath()) 'prismestra-archive-check')
```

This check verifies the published tag, sealed record and asset digests. It can run after the Actions artifact expires and while the environment is configured for a newer release.
