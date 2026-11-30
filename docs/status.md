# Verified status

Prismestra **0.2.3** is available as `Prismestra-Setup-0.2.3.0-x64.exe`. It coordinates lighting and displays on Windows while existing cooling software stays in control of cooling. [Release 0.2.3](https://github.com/376east/prismestra/releases/tag/v0.2.3) · [Device compatibility](compatibility.md)

## Release verification

The 0.2.3 Light and Offline installers installed and launched on hosted Windows under ordinary accounts. Updating from 0.2.2 preserved the exact saved test profile and local bindings. [Windows CI](https://github.com/376east/prismestra/actions/runs/46380069218)

### Earlier release evidence

The published 0.2.2 Light and Offline installers launched on hosted Windows under an ordinary account. Updating from 0.2.1 preserved the saved test profile and bindings. [Windows CI](https://github.com/376east/prismestra/actions/runs/46247911727) · [Exact Offline launch](https://github.com/376east/prismestra/actions/runs/46372211832)

Release CI built Light and Offline Setup from `ba2259d9`. A cold OpenRGB build selected MSVC `14.44.35207` and SDK `10.0.26100.0`. Six hosted Windows lifecycle jobs passed, including standard-account startup, upgrade from the pinned 0.2.0 Setup and the Offline installer fixture. The Offline fixture ran with network access available. [Source commit](https://github.com/376east/prismestra/commit/ba2259d960e9bffacaafd1fa2192dbc2ee225f6b) · [Release CI #46138131335](https://github.com/376east/prismestra/actions/runs/46138131335)

The 0.2.1 Light SHA-256 is `bd2ecdbe4f3ede135d88ee3328963fea39a0fd33c8935986c94492133af88349`. The Offline SHA-256 is `9a0a807b23702de010a6a5b6cff79fc31ef739ffe254da80c5475edc306526ee`. Windows client and physical output acceptance for these files remain open.

The upstream-only OpenRGB build passed a cold Windows Setup run, including upgrade from the last stable installer. The component build selects the MSVC and Windows SDK versions recorded in the dependency lock. [Upstream-only build](https://github.com/376east/prismestra/actions/runs/46130538039) · [Component inputs](openrgb-component-verification.md#build-and-inspect)

The proposed Setup update path adds owner verification before stopping the resident, a protected record for retrying the same installer and a pause of the owned task during file replacement. A separate hosted test on the verified 0.2.1.1 Light Setup removed the application and its registration while the other account was signed out. Its Prismestra Run value survived. The unrelated Run value and both saved files retained their hashes. [Upgrade recovery](windows-installer.md#upgrade-recovery) · [Signed-out hosted test](https://github.com/376east/prismestra/actions/runs/46202710206)

An extended candidate check ran a successful off-screen Win32 software stand on the application bytes packaged in both Setup variants. The stand checks the active language, and the resumed configuration starts its RGB clock when it commits the replacement output plan after Tray Stop. [Hosted editor runs](https://github.com/376east/prismestra/actions/runs/46196196714) · [Windows candidate checks](windows-installer.md#windows-actions-candidates-and-releases)

The off-screen WebView2 software stand recovered the same saved draft after a browser crash. It also confirmed one LCD retry per request, with the neighboring LCD and RGB output continuing during recovery. [Hosted WebView2 checks](https://github.com/376east/prismestra/actions/runs/46201545290)

An off-screen Windows software run opened JSON and ZIP in both Win32 and WebView2. The previous RGB stream stayed on its original generation and continued submitting frames during preview. Apply committed one output revision, switched to the imported scene and resumed frame submission. The saved profile and bindings retained their original bytes. Physical output observations are tracked separately. [Hosted profile import checks](https://github.com/376east/prismestra/actions/runs/46204077503)

Temporary Setup 0.2.1.1 from `9f695e4b` passed the cold build, the full native Windows software suite with Clippy, the staged Win32 stand and all six hosted installer lifecycle jobs in the same attempt. Both installers were retained with matching hashes and toolchain receipts. The lifecycle jobs covered interrupted Stable update recovery and pinned runtime repair. The Offline fixture ran with network access available. Client Windows trials and physical observations have separate evidence. [Complete hosted Setup run](https://github.com/376east/prismestra/actions/runs/46199883015)

The extended acceptance records describe six physical scenarios and verify the higher Light recovery Setup against its retained build archive. The recovery collector records installed file hashes, policy pins and both Windows tasks at each end of the trial. The hardware results for the current candidate are pending. The clean client Setup collector checks for both startup mechanisms. [Physical acceptance](openrgb-component-verification.md#physical-acceptance) · [Windows acceptance](windows-installer.md#clean-client-installation)

## Implemented behavior

Installed startup now restores saved local outputs after a verified prior Prismestra session and its backend have drained. A bounded background search constructs and saves an initial map for supported OpenRGB, Surplife E1 and TT LCD devices, without requiring Add/Apply actions. Existing layout, disabled devices and manual edits take precedence. Paired profile/binding writes recover interrupted commits and preserve conflicting edits. [Startup coordinator](../src/ui/windows/first_run.rs), [discovery and persistence](../src/app/first_run.rs), [migration](../src/app/installed_migration.rs).

Software fixtures cover map geometry, actual generated frames through the engine, save/reload, recovery conflicts and migration provenance. They do not certify a particular device's passive advertisements or physical output. The ordinary-account installer harness additionally requires the real resident startup coordinator to complete a discovery pass and drain normally. Published release notes identify which exact installer ran that harness. [Installer scope](windows-installer.md).

| Area | Implemented and checked | Remaining limit |
|---|---|---|
| Editor and resident engine | WebView2 editor, native fallback, persistent scenes/drafts, rendering after editor closure. Autostart observed on an earlier configured-kit build. | Physical output at sign-in remains open for the current release. |
| PC lighting | Owned headless OpenRGB adapter, SDK6 ownership checks, initial busy-bus deferral, graceful drain and recovery | Mid-scan contention is Partial; kernel calls cannot be universally bounded |
| BLE, LCD and monitor lighting | Direct adapters for selected protocols and temperature inputs. See the historical checks below. | Coverage depends on model, protocol and firmware |
| Home lighting | WLED and Home Assistant setup and output paths with software coverage, plus the Alice pilot | Physical acceptance depends on the device and installation |
| Sleep and helper ownership | Protocol2 uses active Windows time; deterministic sleep/UTC/failure tests | Actual sleep/resume remains separate from simulated tests |
| Delivery | Light and Offline Inno Setup packages, per-user bootstrap, protected own-user backend policy, repair, upgrade and uninstall checks. [Installer contract](windows-installer.md) | See release lifecycle evidence for actual install scope. Cold boot on fresh Windows 10/11, broader hardware validation, signing and bit-identical builds have separate checks. |

## Historical acceptance checkpoints

Release CI built and published Setup 0.2.0 from `2c1675c2`. Quick, Full and four Windows lifecycle jobs passed. They covered offline Setup, standard-account startup, upgrade from Preview 7 and synthetic repair and upgrade. The downloaded EXE matched SHA-256 `0818ed7e00983a40c9616257d4dcaf440a6cdf207941404e50463828f7625482`, and Authenticode inspection returned `NotSigned`. [Release CI #45747426619](https://github.com/376east/prismestra/actions/runs/45747426619)

Preview 10 Setup (0.1.0.10, `75d4396f`) passed software and four Windows lifecycle checks on disposable runners. A separate clean Windows guest on the earlier candidate `7f15be0` covered actual sign-in, empty discovery and tray open and exit. Physical output after sign-in on Preview 10 remained open. [Preview 10 source](https://github.com/376east/prismestra/commit/75d4396f20c7986280ccd794e3b2663ab40ad166) · [Preview 10 CI](https://github.com/376east/prismestra/actions/runs/45138153893) · [Earlier candidate CI](https://github.com/376east/prismestra/actions/runs/45087638746)

### Warm-session observation

The installed application from commit **4c7d15d15a6c1aa78622194c95d30f178c428ccb** passed a five-minute warm-session observation and an owned-only restart with both RAM controllers receiving advancing writes and no instrumented failures. The foreign cooling process/settings and saved scene/config were preserved. Software checks for that revision passed 644 Rust tests, seven ignored entries, strict Clippy/fmt and five exact packaged-EXE stands. [Sanitized receipt](validation/boot-reliability-20261116.json), [push CI](https://github.com/malyarq/prismestra/actions/runs/43823058102), [PR CI](https://github.com/malyarq/prismestra/actions/runs/43823064450).

This checkpoint covers runtime writes and coexistence on one warm-session kit. Reboot and optical FPS were outside its scope. The causes of earlier helper replacement remain unknown. Raw workstation receipts stay local. The repository records sanitized scope and provenance.

### Real reboot on 16 November 2026

On 16 November 2026 the user performed a real reboot with the installed **4c7d15d** binary. Automatic startup and a subsequent 301.074-second observation passed for both RAM controllers, with advancing write counters, no instrumented write failures and unchanged FanControl process/settings during observation. Active scene, bindings, sensor sources and backend configuration matched their pre-boot hashes. The editor-only draft differed and was explicitly recorded without overwriting it. The user reported the other outputs working except LCD. [Sanitized real-boot receipt](validation/realboot-20261116.json).

The LCD's saved USB device was absent; its previous port matched a failed USB descriptor request/code43 node. One explicitly authorized targeted node restart did not restore enumeration. The firmware/power/cable cause is unknown. The real-boot result was **partial**. Bound-interface arrival recovery applies once Windows enumerates the device. Physical LCD return and reconnect remain unverified.

## Physical acceptance after sign-in

An actual Windows reboot/sign-in must start the saved scene without manually opening the program or restarting another application. Observe the expected RAM output for at least five minutes, preserve cooling settings and verify visible PC/BLE/LCD/monitor output separately. Agree the disruptive reboot/sleep timing before performing it. [Startup/recovery contract](startup-recovery.md).

Repository consolidation, green tests and replaying a scheduled task do not close this gate. See [development workflow](development.md) for authoritative files and supported tools.
