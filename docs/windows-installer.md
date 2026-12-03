# Windows installer

Download Setup from [Get Windows Setup](https://376east.github.io/prismestra/?download=1). Use Windows 10 version 1903 (build 18362) or later or Windows 11 on an x64 PC. If the download does not start, choose `Prismestra-Setup-…-x64.exe` from [all release files](https://github.com/376east/prismestra/releases/latest). Device support depends on the model and firmware. See the [compatibility guide](compatibility.md).

## Install and use

1. Double-click Setup in the Windows account you use for Prismestra. Approve the Windows prompt and click **Install** on the Ready to Install page.
2. Leave **Launch Prismestra** selected on the final page and click **Finish**. If Setup asks you to restart, restart Windows and open Prismestra from Start. You can also use Start if you chose to open it later.
3. Check what connected under **Devices**. To change the effect, select a scene and click **Apply scene**. Closing the editor leaves the scene running.

If Setup says it could not change sign-in startup, double-click the same downloaded file again from your usual Windows account. In **Start Prismestra when you sign in**, choose **Turn on**. Opening Setup already elevated can prevent Windows from identifying the ordinary account.

Prismestra 0.2.4 Light and Offline Setup are unsigned. If [Windows SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) shows **Windows protected your PC**, [verify the download](#verify-the-download) first. If the SHA-256 matches and you trust the download, select **More info**, then **Run anyway** if Windows offers it. If policy blocks Setup on a managed PC, contact your administrator.

## Verify the download

GitHub shows the SHA-256 digest beside each installer under **Assets** on the [official release page](https://github.com/376east/prismestra/releases/latest). With PowerShell open in your Downloads folder, run `Get-FileHash -Algorithm SHA256 -LiteralPath '.\FILE'` with `FILE` replaced by the exact name of the installer you downloaded. Compare the result with the checksum on that installer’s release before running it.

Setup installs Prismestra in Program Files. Setup opens in Russian when Windows uses Russian as its display language, and in English otherwise. On a fresh install, sign-in startup, the Start menu shortcut and the desktop shortcut are selected. Clear any option before clicking **Install** to opt out. Updates keep the previous Start menu shortcut choice by default. If PawnIO is missing, Setup also offers it for supported RAM and motherboard lighting.

## Updates and uninstall

On the **Update Prismestra** screen, select **Update** to keep your startup setting and both shortcuts as they are. Open **Change startup and shortcuts** to turn sign-in startup on or off, or to add or remove a shortcut. For an unattended update, use `/MERGETASKS=autostart` to turn sign-in startup on or `/MERGETASKS=disableautostart` to turn it off. Setup applies the startup change only for the verified ordinary account that opened it. Shortcut tasks are `startmenuicon` and `desktopicon` to create, and `removestartmenu` and `removedesktop` to remove.

Choose **Check for updates…** in the notification area to see the installed version and check the official Windows releases. Prismestra checks for newer public releases. After confirmation, Prismestra opens the release notes in your browser so you can download and run Setup. Portable and development builds without a known Setup version show their build version and skip the check.

Installed sessions check release metadata in the background about once a day. The first check begins at least five minutes after startup, and a failed request retries after an hour. The tray menu shows a newer release when available, including after a restart. Clear **Check for updates automatically** in the tray menu to turn background checks off. Prismestra saves this setting and the last successful background check in the Windows user's state directory.

Compatible existing runtimes are reused. The current build needs Visual C++ 14.51.36247.0 or newer and WebView2 105 or newer; the bundled installers can update an older installation. When Windows requests a restart, Setup saves the verified portable source location but does not launch the application or retire prior portable startup tasks. After the restart, the selected sign-in startup launches the app and can import that source; otherwise open it from the Start menu. Rerun Setup after restarting to finish verified retirement of prior portable startup tasks.

The default download is Light Setup. It downloads Microsoft WebView2 when Setup cannot use the runtime already on the machine. Offline Setup includes the full WebView2 Runtime and is available from the same release. See the [verified status](status.md) for the published installers and the checks they passed. For unattended installation, run Setup with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART` and use `/LOG="path"` to save the installation log. Setup checks and installs prerequisites under the same rules in both modes. Review the [Microsoft WebView2 Runtime terms](https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download-section) before deploying.

Each Windows account stores its own scenes, local bindings, assets and editor state under `%LOCALAPPDATA%/Prismestra`. An update replaces application files and the private backend while preserving that data. Setup checks that the required runtimes are ready before asking a running resident to exit normally. It respects unsaved changes. Finish those changes if Setup asks you to close the app.

Uninstall through Windows Settings. It removes the application, its managed backend task and its verified installed sign-in tasks, including tasks for accounts that are signed out. It also clears matching legacy Run values in loaded user profiles. On update, explicitly choosing a new sign-in preference lets Setup clear the original account's exact legacy Run value after applying that choice. Legacy values in unloaded profiles still require separate cleanup. Saved user data remains available for reinstallation. Shared Visual C++, WebView2 and PawnIO installations remain available to other programs. Setup never stops FanControl or other vendor software.

An unambiguous same-user running portable Prismestra session can supply its saved profile, local bindings, media and sensor sources. The new app asks only that verified Prismestra session to exit normally and waits for its owned backend before activating the migrated scene. Unsaved edits can block this handover. Other RGB applications and their profiles are not imported or stopped. Ambiguous profiles are preserved rather than selected arbitrarily.

During the existing installation elevation, Setup can also recognize the pinned legacy Prismestra launcher in that same user's logon tasks. It passes the verified source to an ordinary-user profile preparation step, confirms that exact source was imported, and only then disables those old future triggers. The new startup preference must have been saved successfully first. Running tasks are not stopped; their definitions and access controls are retained in a protected rollback record. Unknown launchers, ambiguous sources and different administrator credentials leave previous entries unchanged and are reported in the Setup log.

## Sign-in startup

After installation, open **Settings → Windows startup** and change **Start Prismestra when I sign in**. Windows requests administrator approval. Prismestra then checks both the scheduled task and any remaining startup entry for the installed copy. Turning off sign-in startup clears that old entry and leaves the current session and lighting running.

Setup installs Prismestra under Program Files and registers it in Windows Settings. If you enable sign-in startup, the task runs as the account that opened Setup, even when another administrator approves installation. At sign-in, Prismestra restores saved outputs and looks for supported new devices. It preserves existing placement and disabled outputs.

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

For packaging or publication, see the [release guide](releasing.md).
