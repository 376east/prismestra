# Windows installer

Download Setup from [Get Windows Setup](https://376east.github.io/prismestra/?download=1). Use Windows 10 version 1903 (build 18362) or later or Windows 11 on an x64 PC. If the download does not start, choose `Prismestra-Setup-…-x64.exe` from [all release files](https://github.com/376east/prismestra/releases/latest). Device support depends on the model and firmware. See the [compatibility guide](compatibility.md).

## Verify the download

The [release notes](https://github.com/376east/prismestra/releases/latest) state whether Setup is signed and list the SHA-256 checksums for Light and Offline. With PowerShell open in your Downloads folder, run `Get-FileHash -Algorithm SHA256 -LiteralPath '.\Prismestra-Setup-0.2.3.0-x64.exe'`, using the name of the file you downloaded. Compare the result with the checksum for that version and installer before running it.

The v0.2.3 installers are unsigned. [Windows SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) may warn about an unrecognized download, and managed Windows policies may block it.

## Install and use

Run Setup from your ordinary Windows account and approve Windows elevation for installation. Setup places protected application files under Program Files and adds a Start-menu entry and Windows uninstall registration. The sign-in startup option registers a task for the ordinary account that opened Setup, including when a different administrator approves elevation. The task starts the resident with ordinary user privileges. Closing the editor keeps the saved scene running. On first launch, Prismestra restores a verified existing profile when it finds one. It can also discover supported local devices and save a scene and initial map automatically. Subsequent sign-ins restore saved outputs and run a bounded discovery pass for additional supported devices. Existing device placement and disabled outputs are preserved.

Updates and repairs keep the current sign-in startup setting by default. Choose **Turn on sign-in startup for this account** or **Turn off sign-in startup for this account** to change it. For an unattended update, use `/MERGETASKS=autostart` to turn it on or `/MERGETASKS=disableautostart` to turn it off. Setup applies the change only for the verified ordinary account that opened it.

Choose **Check for updates…** in the notification area to see the installed version and check the official Windows releases. Prismestra checks for newer public releases. After confirmation, Prismestra opens the release notes in your browser so you can download and run Setup. Portable and development builds without a known Setup version show their build version and skip the check.

Installed sessions check release metadata in the background about once a day. The first check begins at least five minutes after startup, and a failed request retries after an hour. The tray menu shows a newer release when available, including after a restart. Clear **Check for updates automatically** in the tray menu to turn background checks off. Prismestra saves this setting and the last successful background check in the Windows user's state directory.

Compatible existing runtimes are reused. The current build needs Visual C++ 14.51.36247.0 or newer and WebView2 105 or newer; the bundled installers can update an older installation. When Windows requests a restart, Setup saves the verified portable source location but does not launch the application or retire prior portable startup tasks. After the restart, the selected sign-in startup launches the app and can import that source; otherwise open it from the Start menu. Rerun Setup after restarting to finish verified retirement of prior portable startup tasks.

The default download is Light Setup. It downloads Microsoft WebView2 when Setup cannot use the runtime already on the machine. Offline Setup includes the full WebView2 Runtime and is available from the same release. See the [verified status](status.md) for the published installers and the checks they passed. For unattended installation, run Setup with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART` and use `/LOG="path"` to save the installation log. Setup checks and installs prerequisites under the same rules in both modes. Review the [Microsoft WebView2 Runtime terms](https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download-section) before deploying.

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

The [packager](../scripts/package_installer.py) stages the installer inputs. The [Inno Setup script](../scripts/installer/Prismestra.iss) defines installation, and the [native policy tool](../scripts/installer/policy-tool) provisions protected tasks. Prerequisite downloads are locked by size, SHA-256, official origin and Authenticode publisher in `prerequisites.lock.json`. Build dependencies are not installed on the end user's machine.

Use a clean committed checkout, build its app/source release with `scripts/package_release.py`, verify/package the matching PC component, then stage and compile with:

```powershell
python scripts/package_installer.py --app-exe APP_EXE --app-sha256 APP_SHA256 --component-zip COMPONENT_ZIP --component-sha256 COMPONENT_SHA256 --expected-commit COMMIT --version VERSION --output NEW_OUTPUT_DIRECTORY --release-dir APPLICATION_NOTICE_DIRECTORY --prerequisite-lock scripts/installer/prerequisites.lock.json --prerequisite-dir VERIFIED_DOWNLOADS --iscc ISCC_EXE
```

`--test-namespace GUID` creates a separately named lifecycle fixture without drivers, prerequisites or elevated tasks. `test_lifecycle.ps1` distinguishes ordinary interactive startup/live-drain checks from elevated disposable-runner file/repair/upgrade/uninstall checks. Those are different gates. Published release notes record actual results; software fixtures do not certify untested hardware or a cold boot on every Windows version.

### Upgrade recovery

The Setup source checks the installed policy, task, and OpenRGB pins before closing an existing session. A managed update requires the installed owner's ordinary session and the same elevated account. Setup records the exact installer and old and new payload pins before it pauses the owned task and replaces files. The task stays unavailable until its new policy and payload are verified.

Rerunning Setup can restore a missing pinned OpenRGB runtime file from the package. Initial inspection requires protected manifests, directories and Setup helpers, and checks each existing runtime file against its pin. Setup verifies the full target payload before completion.

In v0.2.3, repair and uninstall require the installed `Prismestra.exe`. The unreleased Setup on `master` can repair or remove a registered installation when that file is missing. Repair checks the manifests, installed helpers and existing payload files against their pins, then verifies the restored application. Uninstall verifies the protected application manifest and any owned tasks. [Published v0.2.3 installers](https://github.com/376east/prismestra/releases/tag/v0.2.3) · [Verification status](status.md)

If an update stops during replacement or policy publication, rerun the same Setup file. Setup verifies which installed files already match and removes a retired runtime file only if its bytes match the original manifest. After a hard interruption, the matching Setup preserves protected Inno temporary copies from the OpenRGB runtime in `Program Files/Prismestra-Setup-Recovery/<Setup-SHA-256>` before copying again. Completion verifies both native Setup helpers as well as the application and runtime. The managed task must allow on-demand start. A requested prerequisite restart is reported after completion. An unfinished update returns its own failure code and leaves a repair record. [Inno file extraction](https://github.com/jrsoftware/issrc/blob/is-6_7_4/Projects/Src/Setup.Install.pas#L1056-L1075)

### Windows Actions candidates and releases

Add the new version to [Changelog](../CHANGELOG.md) in the release request so the release notes can link to it at the candidate commit. Update `scripts/installer/stable-upgrade-baseline.lock.json` to the exact Light installer from the published Latest release. CI checks that pin against GitHub and requires a higher installer version. Merge the request into `master` with one `Prismestra-Setup-Candidate: X.Y.Z.0` trailer in the resulting commit message. When squash-merging, include it in the message shown in GitHub.

This single master push runs the full software checks and builds one Light Setup, one Offline Setup and their source archive. Three disposable Windows jobs install and launch Light and Offline under ordinary accounts and verify that an update from the pinned Stable keeps the saved profile and bindings. CI retains `prismestra-minimum-candidate-<attempt>-<version>` after all three reports match the exact packages. The run summary gives the SHA-256 of `SHA256SUMS.txt`.

If a required job fails, reproduce that scenario first. Use **Re-run failed jobs** on the same commit only while its required input artifacts are available. Compiled Setup inputs are retained for 14 days and scenario reports for 30 days. The retention job reuses reports from that run only when they still match the exact candidate files and the pinned previous Setup used for the upgrade check.

Before sealing the release tag, rebuild expired or incomplete inputs with **Re-run all jobs** within GitHub's 30-day rerun window, while the pinned upgrade baseline still matches Latest and the commit remains eligible for promotion. Otherwise, prepare a new release commit against current Latest. Verify any replacement archive and prepare its approval record using its own attempt and digest. For a sealed tag, [recover the original candidate](#publish-the-approved-candidate). [Windows CI](../.github/workflows/windows.yml) · [GitHub reruns](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs)

The Windows 2022 build uses pinned Rust, Inno Setup and OpenRGB inputs. The OpenRGB dependency lock also pins its MSVC toolset and Windows SDK. It verifies the OpenRGB cache before reuse. The prerequisite lock also verifies size and SHA-256 for the configured Microsoft URLs and any approved mirrors. [Build inputs](openrgb-component-verification.md#build-and-inspect)

### Prepare the promotion record

Save the retained archive and its digest before the artifact expires. Run these commands from the exact release checkout with PowerShell 7.4 and authenticated GitHub CLI. Obtain the run and artifact IDs and ZIP digest from that run and the checksum digest from its summary.

```powershell
./scripts/installer/verify_promotion_candidate.ps1 -ReleaseMinimum `
    -WorkflowId $windowsWorkflowId -RunId $runId -RunAttempt $attempt `
    -ArtifactId $artifactId -ArtifactSha256 $artifactSha256 `
    -Commit $commit -InstallerVersion $installerVersion -SumsSha256 $sumsSha256 `
    -OutputDirectory '.local/release'

$release = @{
    Tag = $tag
    CandidateReceipt = '.local/release/promotion-candidate-receipt.json'
    CandidateArchive = '.local/release/candidate.zip'
    ApprovedAt = [DateTimeOffset]::UtcNow.ToString('o')
}
./scripts/installer/prepare_promotion_record.ps1 @release -OutputFile .local/release/approved-draft.json
```

Review the draft against the results of the three hosted checks and the exact packages they used. Keep the ZIP, the approved draft and its SHA-256 together.

### Publish the approved candidate

For an approved publication, create an annotated tag on the exact candidate commit and seal the same draft.

```powershell
$approvedDraftSha256 = (Get-FileHash -LiteralPath .local/release/approved-draft.json).Hash.ToLowerInvariant()
git tag -a $release.Tag -m "Prismestra $($release.Tag)" `
    -m "Prismestra-Promotion-Draft-SHA256: $approvedDraftSha256" $commit
./scripts/installer/prepare_promotion_record.ps1 @release -UseLocalTag `
    -ApprovedDraft .local/release/approved-draft.json -ApprovedDraftSha256 $approvedDraftSha256 `
    -OutputFile .local/release/stable-promotion-record.json
```

Store the sealed record in `STABLE_PROMOTION_RECORD` in the protected `stable-release` environment. The environment requires one deployment policy for the **master branch**. Use a repository tag ruleset to restrict creation, updates and deletions under `v*`. Push the tag, then dispatch **Promote Stable Setup** from `master` and enter the tag in **Annotated release tag to publish**.

The workflow runs publication code from `master`. It checks the live tag, master ancestry, exact master push, current upgrade baseline and approved record. New release drafts list the three hosted checks covered by the exact retained receipt and the scenarios deferred for that release. The workflow uploads the verified Light, Offline and Sources files to one draft and checks the GitHub asset digests before marking it Latest. It then deploys Pages and checks that both public pages serve the links and catalog for that release.

If the retained candidate expires, **Recover a pending release from the protected exact ZIP reserve** is available when `STABLE_RESERVE_ARCHIVE_URL` points to the original ZIP.

### Repair Pages after publication

If Pages fails after publication, check which stable tag is expected to be Latest. After a Pages fix merges, or if the staged Pages artifact expires after one day, start a fresh **Device lookup** run with **Run workflow** on current `master`. When recovering Pages for a specific published release, enter its tag in the optional `release_tag` input. The standalone workflow deploys Pages from the existing release without republishing it. In the post-deploy check, confirm `Verified Latest` names the expected tag and the Windows Setup links and OpenRGB catalog both pass verification. [Device lookup workflow](https://github.com/376east/prismestra/actions/workflows/device-lookup.yml)

## Extended Windows diagnostics

Dispatch Windows CI with `validation=setup` to run the extended hosted checks, including interrupted upgrades and runtime repair. Set `signed_out_uninstall=true` in that dispatch to include the legacy Run reproduction. The clean Windows client matrix and physical device checks run separately. [Windows CI](../.github/workflows/windows.yml)

### Clean client installation

For the clean client trials below, use the `candidate` directory and `promotion-candidate-receipt.json` from the [verified retained release minimum](#prepare-the-promotion-record). For a published release, verify its original retained archive from the exact release checkout with that release's baseline pin, and use the current collector to test those same package bytes. Keep the receipt and extracted directory together. These trials add client evidence independently of publication.

If you have the original ZIP and its verifier-issued receipt, you can [extract it again](../scripts/installer/expand_promotion_archive.ps1) into an empty directory using the receipt's artifact hash, commit, installer version and checksum-list hash.

For a separate diagnostics build, dispatch Windows CI on `master` with `validation=setup` and a four-part `installer_version` ending in `.0` above the [pinned Stable upgrade baseline](../scripts/installer/stable-upgrade-baseline.lock.json). Verify its `prismestra-promotion-candidate-<attempt>-<version>` artifact with the same verifier command, omitting `-ReleaseMinimum` and using the dispatch's run and artifact pins. This receipt covers the staged editor, Offline lifecycle and upgrade recovery for that build. [Candidate verifier](../scripts/installer/verify_promotion_candidate.ps1) · [Client collector](../scripts/installer/test_client_setup.ps1)

Use the same verified candidate on Windows 10 build 18362 and Windows 11 build 22000. On each build, prepare a separate clean client for four scenarios. With WebView2 and Visual C++ already present, test Light with egress blocked. With both runtimes missing, test Light with egress allowed, Light with egress blocked, and Offline with egress blocked. The collector checks client Windows x64, an ordinary interactive account and the observed runtime states. A stale or broken runtime fails preflight. Windows 11 normally includes WebView2, so verify that the prepared image actually meets any missing-runtime scenario before running it. [Microsoft WebView2 Runtime distribution](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/evergreen-vs-fixed-version)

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

Keep the completed `<scenario>.json` with the trial directory. The schema 1 record builder can use this report and rechecks its observations, Setup result and witness. If an archived report lacks a witness, retain it and rerun `-Complete` with the original trial, witness and measurement.

For extended editor and output checks, run JSON and ZIP import in both the Win32 and WebView2 editors and check that output changes only after Apply. Confirm layout changes for OpenRGB, WLED and Surplife. Verify that renaming keeps frames advancing, a route change keeps other outputs running, and an invalid OpenRGB controller description leaves a healthy controller recoverable.

### Uninstall with the startup owner signed out

For the installed task, run the exact candidate Setup from a dedicated standard account and approve elevation with another administrator. Enable **Start Prismestra when I sign in**. Check that the task names the original account in both the principal and the logon trigger, uses ordinary privileges, and starts the protected `Prismestra.exe` with `--installed --autostart`. Observe an actual sign-in and verify the resident's process identity and saved scene. Before signing out, save the profile and local bindings and add a separately named, inert binary Run value. Verify the task is gone after uninstall from the other account and before the original account signs in again. Confirm the saved files and independent Run value still match their original hashes.

Keep the unmigrated Run trial separate. Start with a verified older Prismestra Run value that names the installed executable with `--installed --autostart`. Add a separately named, inert binary Run value and hash its registry value kind and bytes together. Record the hashes of the saved profile and local bindings. Use a separate account to initiate uninstall and record the effective elevated account.

Sign out the target account. Hold exclusive control of its credentials for the trial, with automatic and scheduled target logons disabled. Have an independent observer record the controlled interval from the pre-uninstall check through the immediate post-uninstall check. At both checks, confirm that `Win32_UserProfile.Loaded` is false and both the SID and SID-with-`_Classes` keys are absent in `HKEY_USERS`. Before uninstall, hash the registered uninstaller and the actual installed manifest, app and OpenRGB executable. Run the registered uninstaller and record its exit code. Verify that the app and its uninstall registration have disappeared before signing back in as the target. Then record whether the Prismestra Run value survived and verify both saved files and the independent Run value retain their original hashes. Removal of the Prismestra value is the acceptance criterion for this legacy scenario.

Keep the private observation trace and the original trial report together. Put `uninstall_observations` beside `receipt` in the original report. Use lowercase SHA-256 and the same trial-local salt for all account identifiers. Keep raw SIDs and paths in the private trace.

| Object | Required observations |
| --- | --- |
| `before` | `account_sha256`, `owned_startup_present` and `unrelated_startup_present` as true, plus `unrelated_startup_sha256`, `profile_sha256` and `bindings_sha256` |
| `unloaded_before`, `unloaded_after` | `account_sha256` and false for `loaded`, `hku_sid_present` and `hku_classes_present` |
| `signed_out_window` | `account_sha256`, `method` set to `controlled-account`, observed UTC `started_at` and `finished_at`, `target_logon_observed` as false and `evidence_sha256` of the original trace |
| `uninstaller` | `initiating_account_sha256`, `effective_account_sha256`, the uninstaller's `sha256`, `manifest_sha256`, `app_sha256`, `backend_sha256` and integer `exit_code` of 0 |
| `after` | `account_sha256`, `startup_name_present` as false, `unrelated_startup_present`, `app_removed` and `registration_removed` as true, plus the three preserved hashes from `before` |

### Historical acceptance records

The earlier schema 1 promotion process used the extended acceptance matrix. For that record format, keep one original JSON report per scenario in a local evidence directory. Name the file `<scenario>.json` and include integer `schema: 1` and a `receipt` object with the scenario, observed candidate hashes, conditions, result and timestamps required by the validator. The builder computes `evidence_sha256` from the exact report bytes. Keep the collector's `observations` object intact for the eight clean-install reports. Other reports can use `observations` for additional measurements. The six physical reports also require the [typed physical observations](openrgb-component-verification.md#required-release-observations). The protected record includes normalized receipts, applicable typed observations and each original report's digest. Receipt validity is capped at 30 days from the test.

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

Historical records retain their original draft, tag object and evidence hashes.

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
