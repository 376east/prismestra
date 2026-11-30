# Prismestra product scope

Prismestra brings compatible PC RGB, monitor lighting, Bluetooth controllers and home lights into one scene. It can also show media and read-only temperature readings on supported LCDs. Windows x64 is the current platform. [Device compatibility](docs/compatibility.md)

## Boundaries

- Existing cooling software owns fans and pumps. Prismestra reads temperatures without changing cooling settings.
- Scenes and media can travel with a profile. Hardware bindings and credentials stay local. Import opens a preview until the user applies it.
- Discovery records what a device exposes. Activation validates the binding and gives one writer control of the endpoint. Pending I/O drains before release.

## User experience

The editor shows the active scene, connection status and setup or recovery actions for individual devices. Close the WebView2 window to leave the Rust engine running in the tray, or exit Prismestra to release its resources. The classic Win32 editor is available as a fallback. [Desktop editor](docs/desktop-editor.md)

Schedules target lighting groups. LCD overlays use logical temperature sources, including aggregate RAM and Liquid readings. [Device connections](docs/universal-connections.md) · [Compatibility evidence](docs/compatibility.md#what-counts-as-support)

## Acceptance

The routine release checks cover installation and launch from the exact Light and Offline packages and profile preservation on upgrade from the previous stable release. Physical output after sign-in, clean Windows clients and matched CPU and memory measurements need separate observations. Bit-for-bit reproducibility is still open. [Release results](docs/status.md) · [Windows release workflow](docs/windows-installer.md#windows-actions-candidates-and-releases)
