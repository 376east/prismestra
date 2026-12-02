# Repository and development workflow

Keep Prismestra source in a self-contained Git checkout. Use Git history for previous versions.

## Where things belong

| Path | Purpose |
|---|---|
| `src/` | Rust engine, adapters, device setup and Windows editors; web editor assets live in `src/ui/windows/web/` |
| `resources/` | Runtime assets and fonts used by the application |
| `components/openrgb/` | Pinned upstream submodule, dependency locks, local patch and distribution notices |
| `vendor/openrgb2/` | The explicitly vendored Rust SDK dependency, tracked with its notices |
| `scripts/` | Maintained packaging/setup/verification tools, with tests beside them |
| `tests/`, `examples/` | Integration tests and named engineering stands; examples are not the ordinary launch path |
| `docs/` | Product contracts, compatibility, current status and sanitized dated evidence |
| `.github/workflows/` | CI checks on the actual source revision |
| `target/`, `work/` | Ignored build cache and generated test fixtures; safe to regenerate, not product source |
| `.local/` | Ignored workstation pointers/notes, never credentials or profiles to publish |

Keep installed releases, profiles, private captures, rollback backups and raw acceptance results local. Read the [verified status](status.md) for current results and dated acceptance evidence.

## Runtime boundaries

- [`src/app/runtime.rs`](../src/app/runtime.rs) coordinates an application session. It applies the saved or requested scene, manages output lifecycles and recovery, and gives the editor a snapshot of the session. Its [coordinator](../src/app/runtime/coordinator.rs) owns the runtime outside the window thread.
- [`src/app/first_run/startup.rs`](../src/app/first_run/startup.rs) defines installed first-run phases, retry timing and cancellation. The [Windows host](../src/ui/windows/first_run.rs) runs the handover and discovery jobs, sends output plans to the runtime, saves completed plans and publishes status.
- [`src/runtime/`](../src/runtime/mod.rs) is the frame engine. It renders a shared scene, maps colors to device geometry and schedules output at each device's rate.

Start in `app::first_run` for initial discovery and automatic setup. Start in `app::runtime` for applying a scene, retrying an output or reporting session state to the UI. Start in `runtime` for frame timing, rendering or sending updates to an active output.

## Local setup

Clone the repository with Git and run the commands below from the checkout root. The OpenRGB submodule is needed when building the backend component. The editor preview and checks below work without it.

### Catalog and editor checks

Install Node.js 20 or newer and Python 3.11 or newer for these checks. Run them on Windows, macOS or Linux without installing any project packages.

```text
node --test docs/devices/lookup.test.mjs
python3 scripts/test_build_device_model_catalog.py
node --check src/ui/windows/web/app.js
node tests/native_ui_ipc.cjs
```

On Windows use `py -3` or `python` if your Python install has no `python3` command. For a Rust change on macOS or Linux, install the native [Rust toolchain](https://rustup.rs/) and run `cargo fmt --all -- --check` and `cargo test --locked --lib -- --test-threads=1` for the portable library. Run the library tests serially because some fixtures share simulated hardware endpoints. The native editor and installer require Windows.

### Windows editor preview

On Windows x64, install [rustup](https://rustup.rs/) and the [Visual Studio C++ build tools](https://rust-lang.github.io/rustup/installation/windows-msvc.html) with the **Desktop development with C++** workload, x64 MSVC toolset and Windows SDK. Install the [WebView2 Evergreen Runtime](https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download-section) if it is missing.

In PowerShell, select the Rust toolchain used by [Windows CI](../.github/workflows/windows.yml) for this shell and launch the editor with a fresh temporary profile.

```powershell
$env:RUSTUP_TOOLCHAIN = '1.99.1-x86_64-pc-windows-msvc'
rustup toolchain install $env:RUSTUP_TOOLCHAIN --profile minimal --component rustfmt --component clippy
$previewState = Join-Path ([System.IO.Path]::GetTempPath()) "prismestra-dev-$([guid]::NewGuid())"
cargo run --locked --bin pc-control-ui -- --state-dir "$previewState"
```

This starts the default scene with software outputs. Exit from the Prismestra tray menu when finished. For a packaged build or connected mode, see [portable launch](portable-launch.md).

## Check and build

[Windows CI](https://github.com/376east/prismestra/actions/workflows/windows.yml) shows the results for each source revision.

Merge changes to `master` through a pull request with **Required Windows checks**. Use one squash commit with a concise English title. Set the title explicitly to omit the PR number. Quick checks run on every PR and master push. They cover formatting, embedded editor commands, catalog generation tests and packaged launch guides. A parallel Linux job checks the issue template YAML and stages and tests the site, including download, device lookup and catalog generation from release sources. The required check includes that result.

- Application and application test changes compile the x64 app with Cargo's `ci` profile and check its architecture and VC runtime compatibility. The profile keeps release optimizations, disables link-time optimization, and allows parallel code generation.
- Known prose, issue templates and JSON receipts directly under `docs/validation/` use quick checks. The Linux job validates the receipts and their documentation links.
- Ordinary edits to the existing Inno scripts build Light and run compiler syntax checks for the Offline and lifecycle variants. Changes to component pins, packaging inputs or unknown paths build Light, Offline and Sources. PR Setup builds use the `ci` app profile. Stable candidates use the `release` profile and keep both installers. The [PR scope script](../scripts/select_windows_checks.py) defines the path rules.

A master push with a release candidate trailer packages both installers and verifies their exact bytes. Use `software` or `setup` dispatches for the full Rust suite and Clippy. The extended `setup` run builds its own diagnostic installers and retains the portable QA archive. Follow the [release procedure](releasing.md#windows-actions-candidates-and-releases) for local QA and approval of the verified files.

The required PR jobs run build commands through Git Bash and Python. The manual Setup dispatch tests install, launch and uninstall under a standard user. Enable its Stable upgrade option when changing upgrade or recovery behavior.

The manual `openrgb` mode on hosted `master` warms only the verified OpenRGB cache. It uses the same Windows 2022 runner and exact input key as Setup. Pull requests can read a matching cache entry from `master`. Restored archives pass the bundle validator before use. A cold build exercises parent-pipe and lighting-only on the executable from the candidate component archive.

Run the following commands when checking a full build locally on Windows with the MSVC Rust toolchain:

```powershell
cargo fmt --all -- --check
cargo test --locked -- --test-threads=1
cargo clippy --locked --all-targets -- -D warnings
cargo build --release --locked --bin pc-control-ui
```

The final binary is `target/release/pc-control-ui.exe`. The user-facing product name is Prismestra. CLI preview and activation remain separate; see [portable launch](portable-launch.md). Tests that inspect Windows process/listener tables need ordinary native Windows access. A sandbox denial is recorded separately from a passed native rerun.

For regular edits, use the editor preview above with the checkout's existing Cargo target. For Setup-only edits, use the [local Light build](releasing.md#build-and-verification) with an existing application package and verified OpenRGB component.

To match the application PR build on a machine with the pinned Visual Studio 2022 and SDK, run `python scripts/windows_build_environment.py --build-app`. The app uses `target/x86_64-pc-windows-msvc/ci/pc-control-ui.exe`. To compile with the workstation's own installed MSVC instead, use `cargo build --locked --profile ci --bin pc-control-ui`.

### LCD ACK receipt for installed QA

Set `PRISMESTRA_QA_LCD_RECEIPT` to `<32 lowercase hexadecimal RunId>:<logical LCD ID>` in the
environment of a fresh installed resident in the isolated QA profile. Arm the request before
the selected LCD worker starts. Its first active content frame with a valid ACK can create
`state/qa-lcd-receipt.json` in the installed profile. The file is created once and never replaced.
Use a fresh state directory for each run. Read the complete newline-terminated JSON, verify
the current RunId, resident PID/FILETIME and LCD generation, then compare `jpeg_sha256` and
`jpeg_bytes` with the receiver. The binding hash covers the canonical lowercase HID path
without the `hid:` ownership prefix. Leave the environment variable unset for ordinary sessions.

## Package a specific revision

Use a clean committed checkout and an output directory **outside the repository**:

```powershell
python scripts/package_release.py --expected-commit COMMIT_SHA --output C:/PrismestraArtifacts/release
```

The command builds the portable application and a matching source archive with dependency sources and licenses. Check the archive manifests and test the exact packaged EXE in an isolated profile. See [portable packaging](releasing.md) for the file set and verification steps.

## Build and package the PC component

To build the PC backend, initialize the pinned OpenRGB source with `git submodule update --init --depth 1 -- components/openrgb/upstream`. See [component verification](openrgb-component-verification.md) for the patch, build and verification steps.

Maintained entrypoints are `scripts/components/build_openrgb_dependencies.py`, `build_openrgb.py`, `verify_openrgb_component.py`, `test_actual_openrgb.py` and `test_parent_pipe.py`. Execution gates are opt-in and distinct from static packaging. A component package must carry matching source archives, notices, pins, patch and recipes; use the distribution inventory in `components/openrgb/distribution-assets.json` and its `licenses/` files. Source archives are external build inputs, not repeated multi-megabyte Git attachments. Do not install a kernel driver as a side effect of building or verifying a package.

Package the already verified component with one maintained command:

```powershell
python scripts/components/package_openrgb_component.py `
  --runtime-dir C:/PrismestraArtifacts/component/runtime `
  --inventory C:/PrismestraArtifacts/component/static-inventory.json `
  --source-lock components/openrgb/source-lock.json `
  --dependency-lock components/openrgb/dependency-lock.json `
  --patch components/openrgb/prismestra-pc.patch `
  --source-archives-dir C:/PrismestraArtifacts/component/source `
  --licenses-dir components/openrgb/licenses `
  --recipes-dir scripts/components `
  --asset-manifest components/openrgb/distribution-assets.json `
  --verification-doc docs/openrgb-component-verification.md `
  --output C:/PrismestraArtifacts/Prismestra-OpenRGB-component.zip
```

The output must be new. The packager checks input pins, required sources/notices, path safety and archive payload hashes/CRC; it does not run a binary, install a driver, approve licenses or prove source-to-binary reproducibility. Its tests use synthetic files and no hardware.

## Installations and private task configuration

The portable binary ZIP starts from `Prismestra.exe` and uses native OpenRGB configuration. `Configure OpenRGB.ps1` and `Launch Prismestra.ps1` remain in the corresponding source ZIP for administrator compatibility and development tests. An optional authorized helper must use [the protocol2 clock contract](startup-recovery.md). The development script `scripts/windows/Helper Clock.ps1` checks the launcher-side clock without creating a task or starting a process.

The maintained general installer is described in [Windows installation](windows-installer.md); its lifecycle and privilege tests are separate release gates. Workstation-specific activation/rollback receipts are evidence, not a supported installer to copy for another user's PC. Do not promote old scripts containing fixed paths, PIDs, application versions or permission grants. Keep running installations unchanged when reorganizing source files; update a release through its separately checked update path.
