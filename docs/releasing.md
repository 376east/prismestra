# Building and publishing Prismestra

Follow the [Windows release procedure](#windows-actions-candidates-and-releases) for the public installers. Use the [portable package procedure](#portable-package) for the standalone application and its matching source archive.

## Build and verification

The [packager](../scripts/package_installer.py) stages the installer inputs. The [Inno Setup script](../scripts/installer/Prismestra.iss) defines installation, and the [native policy tool](../scripts/installer/policy-tool) provisions protected tasks. Prerequisite downloads are locked by size, SHA-256, official origin and Authenticode publisher in `prerequisites.lock.json`. Build dependencies are not installed on the end user's machine.

CI and local candidate builds use [`build_windows_candidate.py`](../scripts/build_windows_candidate.py). On a machine with the pinned Windows toolchain, run `python scripts/build_windows_candidate.py --commit COMMIT --version VERSION --output NEW_OUTPUT_DIRECTORY --stable-build` from a clean checkout. Use `--vsdevcmd PATH` to choose a specific Visual Studio installation. CI uses the same builder and gets its version, cache and artifact metadata through Python. PowerShell remains in the manual Windows installer checks.

For local Setup iteration, use `--lightweight` with an existing application package and verified OpenRGB component. Take the application commit and SHA-256 from the application package manifest and keep the component ZIP and its SHA-256. Reuse the prerequisite downloads and Inno compiler from an earlier build. Light needs the pinned WebView2 bootstrapper, VC runtime and PawnIO installer. Give each attempt a fresh output directory.

```powershell
python scripts/package_installer.py --lightweight --app-exe APP_EXE --app-sha256 APP_SHA256 --component-zip COMPONENT_ZIP --component-sha256 COMPONENT_SHA256 --expected-commit APP_COMMIT --version VERSION --output NEW_OUTPUT_DIRECTORY --release-dir APPLICATION_NOTICE_DIRECTORY --prerequisite-lock scripts/installer/prerequisites.lock.json --prerequisite-dir VERIFIED_DOWNLOADS --iscc ISCC_EXE
```

Add `--stage-only` to inspect the staged inputs and generated Inno definitions without compiling Setup. For both installers, add `--offline-output NEW_OFFLINE_DIRECTORY`. The two variants share one native helper build and keep separate manifests and receipts. For public releases, build the app/source package and matching component from the release revision via the [Windows release procedure](#windows-actions-candidates-and-releases).

### Upgrade recovery

The Setup source checks the installed policy, task, and OpenRGB pins before closing an existing session. A managed update requires the installed owner's ordinary session and the same elevated account. Setup records the exact installer and old and new payload pins before it pauses the owned task and replaces files. The task stays unavailable until its new policy and payload are verified.

Rerunning Setup can restore a missing pinned OpenRGB runtime file from the package. Initial inspection requires protected manifests, directories and Setup helpers, and checks each existing runtime file against its pin. Setup verifies the full target payload before completion.

Setup 0.2.4 can repair or remove a registered installation when `Prismestra.exe` is missing. Repair checks the manifests, installed helpers and existing payload files against their pins, then verifies the restored application. Uninstall verifies the protected application manifest and any owned tasks. [Verification status](status.md)

If an update stops during replacement or policy publication, rerun the same Setup file. Setup verifies which installed files already match and removes a retired runtime file only if its bytes match the original manifest. After a hard interruption, the matching Setup preserves protected Inno temporary copies from the OpenRGB runtime in `Program Files/Prismestra-Setup-Recovery/<Setup-SHA-256>` before copying again. Completion verifies both native Setup helpers as well as the application and runtime. The managed task must allow on-demand start. A requested prerequisite restart is reported after completion. An unfinished update returns its own failure code and leaves a repair record. [Inno file extraction](https://github.com/jrsoftware/issrc/blob/is-6_7_4/Projects/Src/Setup.Install.pas#L1056-L1075)

### Windows Actions candidates and releases

Add the new version to [Changelog](../CHANGELOG.md) in the release request so the release notes can link to it at the candidate commit. Update `scripts/installer/stable-upgrade-baseline.lock.json` to the exact Light installer from the published Latest release. CI checks that pin against GitHub and requires a higher installer version. Merge the request into `master` with one `Prismestra-Setup-Candidate: X.Y.Z.0` trailer in the resulting commit message. When squash-merging, set a concise English commit title without a PR number and include the trailer in the message body.

This master push runs quick checks and builds Light Setup, Offline Setup and their source archive. A short Linux job verifies their checksums, manifests and build receipt before retaining `prismestra-stable-candidate-<attempt>-<version>`. The run summary contains the SHA-256 of `SHA256SUMS.txt`.

When Setup, prerequisites or profile migration change, QA downloads the retained candidate and checks the affected scenario locally. Use the actual Light or Offline installer from the candidate and a disposable Windows profile. The [extended Windows diagnostics](#extended-windows-diagnostics) remain available for specific regressions.

Use **Re-run failed jobs** on the same commit while its required input artifacts are available. Compiled Setup inputs are retained for 14 days. The verified candidate is retained for 30 days.

Before sealing the release tag, rebuild expired or incomplete inputs with **Re-run all jobs** within GitHub's 30-day rerun window, while the pinned upgrade baseline still matches Latest and the commit remains eligible for promotion. Otherwise, prepare a new release commit against current Latest. Verify any replacement archive and prepare its approval record using its own attempt and digest. For a sealed tag, [recover the original candidate](#publish-the-approved-candidate). [Windows CI](../.github/workflows/windows.yml) · [GitHub reruns](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs)

The Windows 2022 build uses pinned Rust, Inno Setup and OpenRGB inputs. The OpenRGB dependency lock also pins its MSVC toolset and Windows SDK. It verifies the OpenRGB cache before reuse. The prerequisite lock also verifies size and SHA-256 for the configured Microsoft URLs and any approved mirrors. [Build inputs](openrgb-component-verification.md#build-and-inspect)

### Prepare the promotion record

Prepare the approval on your workstation from the exact release checkout. Use Python 3.11 or later and an authenticated GitHub CLI. Obtain the workflow, run, attempt and artifact IDs and the artifact ZIP digest from the successful run. Use the checksum-list digest from its summary. Choose a new output directory.

```text
python scripts/prepare_stable.py prepare --tag TAG --commit COMMIT --workflow-id WORKFLOW_ID --run-id RUN_ID --run-attempt ATTEMPT --artifact-id ARTIFACT_ID --artifact-sha256 ARTIFACT_SHA256 --sums-sha256 SUMS_SHA256 --output-directory .local/release
```

Review the candidate and keep its ZIP, approval draft and printed SHA-256 together.

### Publish the approved candidate

Create an annotated tag on the candidate commit using the exact approval trailer printed by the preparation command, then seal the same draft locally.

```text
git tag -a TAG -m "Prismestra TAG" -m "Prismestra-Promotion-Draft-SHA256: DRAFT_SHA256" COMMIT
python scripts/prepare_stable.py seal --approved-draft .local/release/approved-draft.json --approved-draft-sha256 DRAFT_SHA256 --output-file .local/release/stable-promotion-record.json
```

Store the sealed record in `STABLE_PROMOTION_RECORD` in the protected `stable-release` environment. The environment requires one deployment policy for the **master branch**. Use a repository tag ruleset to restrict creation, updates and deletions under `v*`. Push the tag, then dispatch **Promote Stable Setup** from `master` and enter the tag in **Annotated release tag to publish**.

The workflow runs publication code from `master`. It checks the live tag, master ancestry, exact master push, current upgrade baseline and approved record. The retained artifact records the exact build and file checksums. Update [release verification](status.md#release-verification) with the scenarios QA actually exercised after publishing. The workflow uploads the verified Light, Offline and Sources files to one draft and checks the GitHub asset digests before marking it Latest. It then deploys Pages and checks that both public pages serve the links and catalog for that release. For the public description, keep the main Windows download first. Briefly explain when Offline Setup is useful, add a short **What’s new** list from the shipped changelog entry, and link to that entry and the corresponding installer sources. Keep the digest lines and release marker when editing the description.

If the retained candidate expires, **Recover a pending release from the protected exact ZIP reserve** is available when `STABLE_RESERVE_ARCHIVE_URL` points to the original ZIP.

### Repair Pages after publication

If Pages fails after publication, check which stable tag is expected to be Latest. After a Pages fix merges, or if the staged Pages artifact expires after one day, start a fresh **Device lookup** run with **Run workflow** on current `master`. When recovering Pages for a specific published release, enter its tag in the optional `release_tag` input. The standalone workflow deploys Pages from the existing release without republishing it. In the post-deploy check, confirm `Verified Latest` names the expected tag and the Windows Setup links and OpenRGB catalog both pass verification. [Device lookup workflow](https://github.com/376east/prismestra/actions/workflows/device-lookup.yml)

## Extended Windows diagnostics

Dispatch [Windows CI](../.github/workflows/windows.yml) with `validation=setup` after changing Setup. It retains the compiled candidate as `prismestra-compiled-<attempt>` and the matching portable ZIP. The hosted check installs Light Setup, starts the app under a fresh standard user and verifies removal of the owned startup task and application while preserving the test user's data. Use a disposable clean Windows installation for an interactive UAC or prerequisite check.

For a migration, recovery or upgrade change, also enable `test_stable_upgrade`. Use a candidate version above the pinned previous Stable. The job verifies the baseline installer and runs the existing update and recovery check. Record the candidate commit, installer SHA-256, Windows build, and the scenarios actually exercised in [verification status](status.md).

Physical output and cold boot require a separate check on the relevant devices. Earlier diagnostics and their acceptance records remain at the [historical revision](https://github.com/376east/prismestra/blob/ff279870cccebd3364efc66a9a883f2f2846f5a7/docs/releasing.md#extended-windows-diagnostics).

## Portable package

Use a clean checkout of the exact commit you verified for the portable package. Packaging requires Python 3.11+, Git, Cargo and a native `x86_64-pc-windows-msvc` toolchain.

```powershell
cargo fetch --locked
python scripts/test_package_release.py
python scripts/test_portable_launcher.py
$releaseCommit = git rev-parse HEAD
python scripts/package_release.py --expected-commit $releaseCommit --output C:\builds\prismestra-release
```

The output directory must not already exist. Use a location outside the checkout or inside its ignored `target` directory. A failed attempt leaves its staging files for inspection; choose a new directory when retrying.

The script archives tracked files at the expected commit, vendors the locked registry dependencies, adds a local Cargo source replacement, and builds that source snapshot offline with a fresh Cargo home. It rejects a dirty checkout and custom Rust flags, remaps source paths in compiled diagnostics, rejects remaining source/home paths embedded in the executable, and checks HEAD again after building. The source archive excludes build outputs and local configuration. See the [implementation](../scripts/package_release.py).

Distribute these files together:

- `prismestra-<version>-<commit>-x86_64-pc-windows-msvc.zip`: application, license texts, launch notes and manifest.
- `prismestra-<version>-<commit>-source.zip`: the same tracked source plus dependency sources and an offline Cargo configuration.
- `SHA256SUMS.txt`: hashes of both archives.

`release-manifest.json` records the exact commit, target, compiler, Cargo version, executable hash, upstream license expressions and the selected license alternatives for this GPL-2.0 distribution. It excludes local Cargo paths and package IDs. Upstream notices are retained; a license identifier alone does not replace the license text. The [explicit selection table](../scripts/package_release.py) rejects unreviewed expressions. It chooses permissive alternatives where available without changing the original source license grants.

Apache-2.0-only dependencies cannot be combined into this GPL-2.0-only distribution. See the [Apache Software Foundation compatibility explanation](https://www.apache.org/licenses/GPL-compatibility.html) and [GNU license list](https://www.gnu.org/licenses/license-list.html#apache2). Choosing GPL-3.0 for original project files would not relicense a GPL-2.0-only dependency.

To rebuild from the source archive, install the recorded compiler/toolchain and Windows build tools, then run `cargo build --release --locked --offline --target x86_64-pc-windows-msvc --bin pc-control-ui` inside `prismestra-source`. The archive records the build inputs and commands. Byte-for-byte reproducibility across machines is still unverified.

Before publishing, test the packaged executable with a clean state directory, verify its checksum, and complete the applicable editor, engine lifecycle, device and resource checks. Passing software CI does not certify physical devices. Never package credentials or private hardware bindings. Release artifacts must match the tested final commit.

The MSVC binary dynamically imports `VCRUNTIME140.dll`. The launch notes point to [Microsoft's supported x64 Visual C++ v14 runtime](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist#latest-supported-redistributable-version); the runtime installer is not bundled. Execution on a clean Windows installation without development tools remains a separate acceptance check.

The [portable entry point](portable-launch.md) is `Prismestra.exe`. The package copies its supporting files from an explicit source allowlist and records their hashes in `launch_files_sha256` in the manifest. No `data` directory, personal profile, local connection file or credential is copied into the release. Test direct startup from the extracted package with an isolated writable folder and fixture data.

The Windows CI dispatch with `validation=setup` retains the original Windows x64 portable ZIP as the Actions artifact `prismestra-portable-candidate-<attempt>`. Verify it with the accompanying `SHA256SUMS.txt`, then compare the ZIP's `Prismestra/release-manifest.json` commit and executable hash with the Setup candidate's `commit` and `app_sha256`. Use it to test portable startup against the same app binary as Setup.
