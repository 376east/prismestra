# Desktop editor

The editor loads resources embedded in Prismestra. WebView2 renders the window. The Rust session owns scenes, device connections and temperature sources. [Embedded host](../src/ui/windows/web_shell.rs) · [Command bridge](../src/ui/windows/modern.rs) · [Native forms](../src/ui/windows/native_forms.rs)

## Scenes and profiles

A library scene stores RGB effect settings. Use **Apply scene** to change the active lighting. The preview and library thumbnails use the engine's renderer on a sample grid. Your device layout belongs to the profile. [Scene renderer](../src/runtime/scene.rs) · [Scene library](../src/ui/catalog.rs)

To change one mapped RGB device, open **Set up RGB devices** in the scene editor, select the device, and expand **Device appearance**. Its LED points preview the selected effect and palette. **Use scene appearance** restores inheritance. Save a copy in the library to keep both versions.

To manage a saved scene's Alice light, open its lamp button in the editor or on the library card. The binding stores brightness and can turn on the lamp. For manual color controls on supported lights, open **Alice lights** in **Devices** or **Lamp controls** in **Settings**.

Device topology, output groups, LCD media, screen capture and temperature routes belong to the profile. Open **Settings → Profile** to open or save a profile, write a separate JSON copy in installed mode, or export the profile and its media as a ZIP. Local hardware bindings and credentials stay separate. Applying a connection is an explicit hardware operation. See [profiles](../src/app/document.rs) and [connections](../src/ui/windows/connections.rs).

**Scene file** opens a composition preview with a copy of the current draft. Add color layers, set their opacity, select a region for one logical LCD and choose the ordered edges for one logical strip. **Open file…** and **Save file…** use a scene JSON file. The preview draws the LCD and strip from the same composed frame. Use the scene library for named RGB effects and the profile for physical outputs. [Scene files](../src/app/scene_file.rs) · [Preview](../src/app/scene_file/preview.rs)

In **Screen**, choose **Scene edges** as the strip source to follow the active RGB scene. LEDs sample the perimeter clockwise from the top left. The existing reverse setting flips the order. The profile keeps the selected source and retains the monitor settings for switching back. A strip using scene edges does not need a local monitor binding. [Routing and geometry](../src/app/ambient.rs)

Closing the editor first requests the latest RGB draft and waits for its atomic save. A save error or timeout keeps the editor open. If the close confirmation appears for unapplied fields, choose **Return to edits** to keep editing or **Close without applying** to discard those field edits. The active scene keeps running in the tray. [Close handshake](../src/ui/windows/modern.rs)

**Turn lights off** in the editor requests darkness for the active lighting groups. **Stop lighting and LCD output** in the tray releases the devices and keeps Prismestra running. Use **Turn lights on** to resume the last applied connections. **Exit** releases the devices and closes Prismestra. Some controllers hold their last color after release. [Lighting state](../src/app/runtime.rs) · [Tray actions](../src/ui/windows/resident.rs)

## ARGB channels

In **Devices**, choose **Open ARGB settings** on a discovered controller or open **ARGB channels** from the properties of a device bound to managed OpenRGB. A discovered controller can also offer **View ARGB channels** for preview only. The editor reads channel sizes and limits from SDK6 without activating any output. A fixed or automatic zone shows its current size. For a manually sized zone, choose a fan or strip template, or enter the exact number of addressable LEDs for the channel. The ring or strip previews the number of addresses. A passive splitter repeats the same addresses on every branch, so use the longest branch's address count.

The starter counts are based on published specifications: 8 and 12 for fans, and 10, 30 and 60 for strips. Match the count to the actual model and strip length. [Corsair SP RGB Elite](https://www.corsair.com/newsroom/press-release/your-guiding-light-for-great-cooling-corsair-launches-sp-rgb-elite-fan-series) · [ARCTIC P12 PWM PST A-RGB](https://www.arctic.de/en/P12-PWM-PST/) · [Corsair Lighting Node PRO guide](https://assets.corsair.com/image/upload/corsairmedia/sys_master/productcontent/WW_LightingNodePRO_QSG_revAD_.pdf) · [Adafruit RGB NeoPixel strips](https://learn.adafruit.com/adafruit-neopixel-uberguide/neopixel-strips)

The installed app can save a size for an empty manual channel when its protected OpenRGB helper owns the selected controller. Saving briefly restarts that OpenRGB backend and checks the new count in SDK6. Other outputs using that backend can pause during the restart. After the controller reports the new layout, rediscover it and save and apply its updated binding. [Managed OpenRGB](managed-openrgb.md)

## Runtime and recovery

The new editor requires Windows x64 and Microsoft Edge WebView2 Runtime 105 or newer. Microsoft describes runtime installation and servicing in its [distribution guide](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution). All editor resources are local. Navigation, resource requests, downloads, new windows and permissions are restricted by the host; the browser frontend cannot issue network requests through its page policy. Device backends retain their own explicit network connections.

Use `Prismestra.exe --classic-editor` to open the former Win32 surface. If the new host fails to initialize, its error is shown on that surface. A normal launch requires access to the user's taskbar/tray; the restricted test sandbox does not provide it.

Settings directories now also contain `scene-library.json`, `editor-scene-draft.json` and a `webview-editor` browser data directory. The first two are validated application data, not browser project storage. Invalid existing catalog/draft files are preserved; initialization reports their error. Do not publish a personal settings directory.

## Verification boundaries

For a configured local profile, `Prismestra.exe --project profile.json --state-dir state --start-connected` opens the saved hardware outputs and starts the exact saved temperature routes at startup. The connection file is `state/lighting-local.json`; assets and sensor routes remain in the same state directory as the editor. Missing or incompatible bindings produce an error rather than selecting another device or inventing temperatures. No discovery runs automatically. The flag requires an explicit profile and is forbidden in snapshots and selftests. Without the flag, startup remains a software preview. Source: [startup options](../src/ui/windows.rs), [saved source subscriptions](../src/ui/windows/sources/bindings.rs).

Rust, editor and packaging checks run in Windows CI. For a physical-output or clean-installation report, record the tested executable revision, Windows version, device model and observed behavior. [Verification status](status.md)
