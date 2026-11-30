# Portable launch

Use the binary ZIP produced by the [development package script](development.md#package-a-specific-revision), then extract it to a folder you can write to. Public releases provide Windows Setup and a separate source ZIP. The portable binary reads its data beside the executable and uses the current Windows account. It can start a configured [managed OpenRGB backend](managed-openrgb.md).

## First setup

1. Open `Prismestra.exe` from the extracted folder. With the adjacent release manifest, this opens a software preview without activating saved hardware outputs.
2. Create your device layout or open an exported profile using the editor. Inspect the Connections page and configure the supported devices on this PC. Saving connection settings and applying them are separate actions. See [connection behavior](universal-connections.md).
3. Save your profile as `data/profile.json` inside the extracted folder. To move the profile and its LCD media, choose **Export profile**. Open the exported ZIP on the other PC to import its media, then save the imported profile as `data/profile.json`.
4. To activate the saved connections, create a Windows shortcut. Set its target to `"C:\path\to\Prismestra.exe" --portable --start-connected`. Exit the existing session from the tray before switching modes. Start the new shortcut to restore the saved scene and its local connections, including configured temperature routes.

Preview opens `data/profile.json` when it exists and the default scene otherwise. Connected mode requires both the profile and `data/state/lighting-local.json`. Missing inputs show a startup error. The application validates the profile, saved connections and device capabilities at runtime.

Closing the editor leaves the resident engine in the tray. Exit from its menu to stop the session. Repeating the direct launch for the same portable folder opens the editor in the existing session. To switch modes, save changes and exit before starting the other shortcut.

If Windows temporarily refuses the tray icon, the engine continues and registration retries with backoff. Until the icon is registered, closing the editor keeps the window accessible instead of hiding the only entry point. Explorer/taskbar recreation triggers a new registration attempt; restarting Explorer or another application is not an automatic recovery action.

Native startup errors appear in a dialog. After dismissing the dialog, the process exits with a nonzero status. Device readiness is reported separately in the application.

## What moves with the folder

| Location | Contents |
| --- | --- |
| `data/profile.json` | Saved scene, layout, capture and LCD configuration |
| `data/state/` | Local connection bindings, sensor routes, imported media, scene library and editor state |
| Windows Credential Manager | Home Assistant tokens, outside the folder |

The packaged ZIP starts with empty user data. Keep your populated folder private. **Export profile** includes the current profile and its media. Back up `data/state/scene-library.json` separately to keep **My scenes**. Local bindings and credentials stay on this PC. On another PC, review the local connections and temperature sources and enter the Home Assistant key before activating outputs.

## OpenRGB and prerequisites

For devices using the OpenRGB adapter, configure [managed local OpenRGB](managed-openrgb.md) or run a compatible external OpenRGB SDK6 server and set its endpoint in Connections. Direct BLE, Skydimo, LCD, WLED and Home Assistant paths do not become OpenRGB devices through this launcher. Another application's ownership can prevent activation. Keep your fan and pump software running; Prismestra does not control cooling.

The package retains the Windows x64, Visual C++ v14 and WebView2 requirements described in `START-HERE.md`. To use the classic editor, add `--portable --classic-editor` to the Windows shortcut target. Add `--start-connected` there when you want to activate the saved connections.

Keep the application and its data together when updating. Exit the session first, back up your data, and replace program files while preserving `data`. This retains local bindings, managed OpenRGB configuration and any authorized task reference. Managed backend paths and existing task actions refer to specific locations on this PC. Review them before starting from a different location.

## Moving an existing shortcut

Replace a shortcut to **Open Prismestra.cmd** with one to `Prismestra.exe`. For **Start saved scene.cmd**, add `--portable --start-connected` to the EXE shortcut target. Exit any running session in that folder before switching modes. Keep the existing `data` folder next to the executable.

[Native entry point](../src/ui/windows/portable.rs) · [Startup and validation](../src/ui/windows.rs) · [Windows CI](../.github/workflows/windows.yml)
