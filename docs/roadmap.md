# Product direction

Prismestra combines local PC lighting, supported BLE controllers, LCD content and home lighting in one scene. It reuses OpenRGB, WLED and Home Assistant where they expose the needed operations. Fan and pump control remain outside this product. Support depends on the device model, firmware and connection.

## Implemented foundation

The source includes the scene engine and editor, resident tray lifecycle, separate portable profiles and private connections, OpenRGB/WLED/Home Assistant discovery and capability handling, Surplife E1 controller capacity checks, LCD composition, read-only temperature routes and bounded output recovery. See [desktop behavior](desktop-editor.md), [connections](universal-connections.md) and the [compatibility matrix](compatibility.md) for evidence and limits.

Windows Setup bundles the PC lighting backend and offers startup at sign-in. Portable builds use folder-relative state and can activate saved outputs through an explicit launch option. [Windows Setup](windows-installer.md) · [Portable builds](portable-launch.md)

## Next stages

1. **Make setup easier to complete.** Verify first launch with an empty profile, including discovery, layout, saving, replacing a connection and recovering after a disconnect.
2. **Measure the current product.** Measure CPU and memory across the complete process tree with the editor open and closed. Use the same scene, output rate, capture stimulus and LCD workload for the baseline and comparison.
3. **Finish clean Windows client checks.** Run the published Setup paths on fresh Windows 10 and Windows 11 clients. Check missing prerequisites, sign-in startup and profile preservation across updates.
4. **Expand through existing standards.** Evaluate Windows Dynamic Lighting (LampArray) on an exact model and verify what its Windows deployment path requires. Additional LCD and BLE families need a specific protocol, fixtures and a visible setup path before hardware support can be claimed. Importing SignalRGB plugins is not part of the current plan.

The [device backlog](devices/expansion.md) lists the remaining hardware checks, including WLED, Home Assistant and additional BLE controllers. Use protocol fixtures and local test servers for software behavior, and record the exact device and tested build for physical results.
