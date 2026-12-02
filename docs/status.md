# Verification status

See the [latest public release](https://github.com/376east/prismestra/releases/latest) for Windows installers. Use Light Setup for a normal installation or choose Offline Setup from the release files.

## Release verification

Pull requests run the quick checks and staged site checks. Application and test changes also build the Windows executable with the faster Cargo `ci` profile. Inno script edits build Light and check Offline source syntax. Packaging input changes build both Setup variants. Stable candidates use the release profile and retain both installers and Sources after verifying their checksums and receipts. QA can test the affected installation or upgrade scenario locally with those files. Full Rust tests and Clippy are available through the manual software workflow. The Setup dispatch also checks install, launch and uninstall under a standard user, with a separate option for the pinned Stable upgrade.

Hosted Windows tests installed and launched both 0.2.4 installers under ordinary accounts. An update from 0.2.3 preserved the test profile and local device bindings byte for byte. Physical devices, the full Windows 10/11 client matrix, uncommon upgrade paths and signed-out legacy startup cleanup remain outside these checks. [Windows release checks](https://github.com/376east/prismestra/actions/runs/46519620014)

## What the software checks cover

- **Website and device catalog.** Required PR checks stage all four preview images, exercise direct Setup download and lookup from the staged site, and generate a catalog from a synthetic release Sources ZIP. They also check that the tracked catalog matches the pinned OpenRGB revision. The release workflow verifies the deployed download links and catalog for the published tag.
- **First run.** The resident can save an initial map for supported OpenRGB, Surplife E1 and Thermaltake LCD devices. Existing layouts, disabled outputs and manual edits take precedence. Fixtures cover discovery, generated frames, interrupted saves and migration. [Startup coordinator](../src/ui/windows/first_run.rs) · [First-run tests](../src/app/first_run.rs)
- **Output recovery.** The engine retries individual RGB and LCD outputs and keeps independent outputs running. Managed OpenRGB can defer initial detection on a busy bus. Mid-scan contention can leave the inventory incomplete until a fresh scan. [Managed OpenRGB](managed-openrgb.md)
- **Setup.** The package has separate checks for file ownership, repair, upgrading and uninstall. The release verification above records the scope for the published installers. [Windows installer](windows-installer.md)

See [device compatibility](compatibility.md) for models, connection requirements and evidence for each backend.

## Physical acceptance after sign-in

On 16 November 2026, the installed build at `4c7d15d` restored the saved scene after a real Windows sign-in. Two RAM controllers received writes for five minutes with the cooling software and its settings intact. That session was partial because Windows could not enumerate the saved LCD. [Warm-session receipt](validation/boot-reliability-20261116.json) · [Reboot receipt](validation/realboot-20261116.json)

Current-release physical acceptance still requires the exact installed binary, a real sign-in and observation of each expected output. Record sleep and resume, LCD reconnection and other physical paths separately. [Startup and recovery checks](startup-recovery.md)
