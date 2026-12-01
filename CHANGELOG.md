# Changelog

This file records notable changes to Prismestra. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Public release numbers use [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

[Download for Windows](https://376east.github.io/prismestra/?download=1) · [Device compatibility](docs/compatibility.md)

## Unreleased

### Changed

- **Windows Setup.** Setup offers an optional desktop shortcut and opens Prismestra from its final page. Sign-in startup is opt-in on a fresh install.
- **Windows startup.** Turn sign-in startup on or off from Settings after installation.
- **Editor language.** Prismestra defaults to Russian on Russian Windows accounts and keeps any saved language choice.

<a name="release-024"></a>

## 0.2.4 - 2026-11-30

### Changed

- **Device search.** Browse devices by category, find models by alternate names, and clear filters that hide matching models. Results explain which connection can control lighting and LCDs and link to setup instructions where available. [Device catalog](https://376east.github.io/prismestra/devices/)
- **Skydimo Serial.** A compatible CH340 serial controller can share a scene with built-in OpenRGB after an administrator disables two OpenRGB detectors. [Managed OpenRGB](docs/managed-openrgb.md#managed-rescan-and-skydimo-coexistence)
- **Windows updates.** The tray offers updates from published stable releases.

### Fixed

- **OpenRGB.** ENE SMBus transfers stop when register selection fails. If a managed scan was interrupted, use the tray to stop Prismestra's outputs and the editor to turn them back on and start a fresh scan. [Managed OpenRGB](docs/managed-openrgb.md#managed-rescan-and-skydimo-coexistence)
- **Windows Setup.** Repair and uninstall work for a registered installation even when the Prismestra executable is missing. [Upgrade recovery](docs/releasing.md#upgrade-recovery)

<a name="release-023"></a>

## 0.2.3 - 2026-11-30

### Changed

- **Lighting in the background.** The editor runs separately from the lighting process. Reopening the editor reconnects it to the running session.
- **Windows updates.** Setup checks the application and its OpenRGB backend before completing an upgrade. Updating from 0.2.2 preserved the saved profile and device connections in the [release checks](https://github.com/376east/prismestra/actions/runs/46380069218).
- **Device catalog.** The website looks up devices against the OpenRGB version that comes with the published Setup.

## 0.2.2

Light and Offline Setup launched on hosted Windows. Updating from 0.2.1 preserved the profile and device connections. The 0.2.2 Light installer served as the baseline for the [0.2.3 upgrade check](#release-023).

## 0.2.1 - 2026-11-28

### Changed

- **Windows Setup.** The default download installs Microsoft WebView2 from Microsoft when required. A separate offline installer includes the full runtime.

- **Download and device lookup.** Download Setup from the product website, README or device catalog. The catalog separates models listed by OpenRGB from models where live-scene support has been checked.
- **Updates.** The tray check uses the app language and offers newer releases. Setup blocks installation over a newer version.

### Fixed

- **First-run discovery.** Find devices remains available after Prismestra automatically connects the first device. The search can be repeated after saving edits to the same profile.
- **Scene edges and RGB status.** Effects that use audio or other inputs can start when monitor lighting is the only scene output. After turning a group back on, its RGB status waits for a new frame submission.
- **Wake from sleep.** RGB and LCD output can resume while a screen capture or temperature reader finishes. Monitor lights can use the scene colors while capture reconnects.
- **LCD status.** After a quick power change, Devices waits for the LCD to acknowledge the current frame or blanking command.
- **Profile recovery.** If another editor saves the profile during automatic device setup, Prismestra preserves the edited file. If recovery is still pending or the saved connections no longer match, the profile opens in preview with steps to finish recovery or repair the connections.

## 0.2.0 - 2026-11-26

First stable Windows release.

### Added

- **Alice lamps.** Sign in with Yandex ID under Settings → Lamp controls, select a lamp, and optionally save its brightness with a scene. [Scene lamp binding](https://github.com/376east/prismestra/pull/221)
- **ARGB channel preview.** Preview the LED layout for a motherboard channel before configuring its first LED count. [ARGB preview](https://github.com/376east/prismestra/pull/233)
- **English and Russian.** The app starts in English by default. Choose Russian in Settings to use it on future launches. [Language settings](https://github.com/376east/prismestra/pull/240)

### Changed

- **Scene editor.** Apply scene changes the active lighting. Save to library stores a version for later. Each action has its own confirmation. [Scene actions](https://github.com/376east/prismestra/pull/240)
- **Device status.** After a scene is applied, Devices shows delivery separately for each output. A failed write is visible even if the scene itself was accepted. [Output status](https://github.com/376east/prismestra/pull/278)
- **Connection settings.** Save pending connection edits before applying a scene. The editor points you to the unsaved settings. [Connection edits](https://github.com/376east/prismestra/pull/284)

### Fixed

- **Startup profile.** Saving the active installed profile updates the copy loaded at the next Windows sign-in. [Profile save](https://github.com/376east/prismestra/pull/255)
- **Tray controls.** After Stop outputs, turning lighting on again resumes the last applied scene. [Resume](https://github.com/376east/prismestra/pull/286)
- **Monitor lighting.** When screen capture stops, the output uses the scene’s edge colors. It returns to screen colors when capture resumes. [Screen fallback](https://github.com/376east/prismestra/pull/281)
- **LCD.** Temperature cards keep their saved position. Static images skip duplicate frame writes, and the LCD can resume when the same USB interface returns. [Card placement](https://github.com/376east/prismestra/pull/215) · [LCD recovery](https://github.com/376east/prismestra/pull/258)
- **Surplife E1.** Turning the strip off works with the default Bluetooth packet size. [BLE lights off](https://github.com/376east/prismestra/pull/257)
- **Alice lamps.** If the response to a command is lost, the app keeps the last observed lamp state and reports that the command outcome is unknown. [Command status](https://github.com/376east/prismestra/pull/279)

## 0.1.0

Initial development series.

- Built the Rust scene engine to render lighting across devices from a shared layout, with effects, schedules and screen capture.
- Added OpenRGB for PC components, WLED and Home Assistant for network lights, and direct connections for selected Bluetooth and USB devices. Supported Thermaltake LCDs could show images, GIFs and temperatures.
- Added a Windows editor and a tray process to keep the scene running after the editor closed. Scenes and media could be exported separately from local device connections and credentials.
