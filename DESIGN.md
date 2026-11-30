# Desktop interface integration

The default editor uses embedded WebView2 assets. [ui.css](src/ui/windows/web/ui.css) defines the graphite palette, local Source Sans 3 font, 36 px buttons, 32 px icon buttons and corner radii for panels and dialogs. The scene editor exposes the palette, speed and brightness where the effect uses them. **Advanced** holds frame rate, color adjustments and additional effect controls.

The frontend displays state and sends commands to Rust. Rust owns the hardware, validates settings and saves scene drafts and the scene library. Connection form snapshots omit credential values. [Desktop editor behavior](docs/desktop-editor.md) · [Native form adapter](src/ui/windows/native_forms.rs)

---

# Classic editor reference

`--classic-editor` opens the Win32 editor. Keep familiar Windows controls, keyboard navigation, readable status text and per-monitor DPI scaling. The scene canvas is the main view. Keep scene and device settings grouped and schedule editing separate, with the time zone and daily times visible.

Diagnostic snapshots render the native window and its controls in a borderless off-screen window at an explicit DPI. Use them to check narrow and wide layouts at 96 and 144 DPI. Check interactive resizing and hardware behavior separately. [Win32 editor and diagnostic stands](src/ui/windows.rs) · [Common Controls 6 manifest](resources/ui.manifest)
