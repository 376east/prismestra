# Local bindings in the native Connections editor

Connections stores physical addresses in `lighting-local.json` under the selected state directory, or in the file supplied with `--native-lighting`. Local addresses stay out of the portable profile. Saving connection settings leaves the active output plan in place. [Workspace](../../app/lighting_bindings.rs) · [Native Connections editor](../../ui/windows/connections.rs)

1. Add a logical device or screen-lighting source. Select it in Connections.
2. For a supported discovery route, choose **Find devices** and select a result. Discovery does not select the first result for you.
3. Review and save the fields. Incomplete or older bindings can be opened for repair. Hardware activation requires a complete, valid binding.
4. To replace hardware, save the replacement address against the existing logical ID. Remove orphaned bindings explicitly after deleting their source.
5. Choose **Apply** to prepare deferred output factories. The installed editor checks that its workspace still matches the file. The portable path reads the saved file. The preflight rejects an incomplete or incompatible plan before stopping the previous outputs. The Runtime's drain and persistence steps then govern the switch.
6. If opening the new output fails, fix the binding and apply it again or use the native editor's explicit **Return** operation. Return waits for the current outputs to drain and restores the previous factories without rewriting the saved bindings. A journal persistence failure offers retry or cancellation. [Output setup](../../app/lighting_outputs.rs) · [Runtime output replacement](../../app/runtime/outputs.rs)

The native editor reports the current mode and applied bindings separately from saved settings. A device can open successfully before frame submission or visible output is confirmed. The editor blocks leaving or closing with an unconfirmed edit. If the file changes on disk between read and save, the editor keeps the local edits and prompts for reload. This check detects ordinary external changes before the write. It provides no interprocess transaction.

## Direct discovery boundaries

- Fusion2 and supported Valkyrie devices use HID metadata and descriptor checks. Discovery does not send feature reports.
- TT LCD checks display-interface metadata without opening the frame stream.
- Monitor discovery uses Windows display descriptors without starting capture.
- Skydimo lists candidate CH340/COM metadata without opening the port or querying a hexadecimal controller ID. Enter a confirmed ID separately.
- The legacy door BLE strip takes a known MAC address. Surplife E1 uses its separate capability discovery.
- ENE RAM takes a verified module and address. Discovery does not scan SMBus.

See the [discovery implementation](../../app/lighting_bindings/discovery.rs) and [connection guide](../../../docs/universal-connections.md) for current routes, including OpenRGB and network lights.

The original off-screen native editor stand used software factories. Snapshot mode has no native activation capability. The Return operation retains one compatible previous plan in the current process, consumes it on use and leaves the saved file independent. The historical check did not exercise physical hardware or machine-wide ownership against other RGB programs.
