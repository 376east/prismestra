# Compatibility

Search by model to see the available lighting and display connections. **Supported** means a match in the OpenRGB version included in Setup or an available Prismestra connection. Follow the conditions on the card. For OpenRGB lighting, the detected controller must offer Direct mode to run Prismestra scenes. **Scenes unavailable** marks a controller that lacks a usable Direct mode. **Requires a separate OpenRGB server** identifies a connection that needs its own SDK6 server, such as supported Govee LAN lighting with Direct mode. [Find your device](https://376east.github.io/prismestra/devices/)

**Compatible models** marks a driver that supports a family of devices or a shared controller. Search for your retail name, board code or USB ID when available. A shared ID can match several models. **Protocol support** means the device needs the matching firmware or a configured connection. A device can have separate entries for RGB lighting and its LCD.

**Compatibility unconfirmed** means a model has been identified and its controller, firmware or connection still needs checking. **Not supported yet** identifies a known connection that Prismestra does not implement.

| Device family | How to connect | Verification scope |
| --- | --- | --- |
| Lighting through OpenRGB | Setup includes an SDK6 backend. First run searches for Direct-capable controllers. Use **Devices → Find devices** to search again when available. | Inventory and frame submissions checked on one kit at `6839f196`. Visible output depends on the controller, firmware and connection. |
| Bluetooth lighting | First run searches for supported Surplife E1 controllers. Known legacy BLE profiles can be configured manually. | A 13 November 2026 research probe lit one LED on one 153-point strip. Native capability checks and other models need separate acceptance. [Probe record](validation/surplife-153.json) |
| LCD displays | First run searches for supported Thermaltake USB interfaces. Check the saved device connection if Windows can see the LCD but the app cannot. | JPEG acknowledgments and temperature reads checked on one TT 264A:233C at `6839f196`. |
| Skydimo RGB | Use a configured connection for a supported model. | Frame submissions recorded for one configured output at `6839f196`. See the [local kit record](validation/windows-local-kit.json). |
| WLED | WLED is firmware for networked LED controllers. Find one on the LAN or enter its address. Prismestra sends per-pixel animation over DDP. | Software receiver tests. Physical output still needs acceptance. |
| Home Assistant | Find the server on the LAN or enter its URL, save a token and select a light for whole-light commands. | Software and HTTP fixture tests. Physical output still needs acceptance. |
| Alice pilot | In **Settings → Lamp controls**, sign in with Yandex ID and select a supported lamp for on/off and brightness controls. Saved scenes can also apply lamp brightness. | Physical lamp output remains unverified. [Alice setup](universal-connections.md#alice-pilot) |

For manual setup, open **Devices**, choose a **Device family** and click **Add device** in the form. Choose **Apply device settings**, then open **Connections** and select the device and its connection. In Windows Setup installations, choose **Save draft**, then **Apply**. LED layouts may need manual configuration. [First-run setup](windows-installer.md) · [Device connections](universal-connections.md)

Keep FanControl running for fans and pumps. Assign one lighting writer to each device. If a WLED controller also appears in Home Assistant, choose one route and check whether other automations control it. [Choose one WLED write path](universal-connections.md#choose-one-write-path-for-a-wled-controller)

[Device expansion backlog](devices/expansion.md) tracks known protocols that still need an adapter or verification.

## Device paths and evidence

Each hardware observation below applies to the recorded build or research probe. See [release status](status.md) for installer checks and [device connections](universal-connections.md) for setup and recovery.

| Path | Implemented scope | Software evidence | Hardware observations |
| --- | --- | --- | --- |
| OpenRGB SDK6 | Explicit server, read-only discovery, complete-controller geometry, stable local binding, explicit Apply and direct colors | [Adapter](../src/transport/openrgb.rs), [packet tests](../src/transport/openrgb_tests.rs), [integration tests](../tests/openrgb_pipeline.rs), [patches](../vendor/openrgb2/LOCAL-CHANGES.md) | Inventory and frame submissions checked on one [local kit](validation/windows-local-kit.json) on 9 November 2026 at `6839f196`. Visible colors were outside that check. |
| WLED DDP | LAN discovery or explicit endpoint, reported LED count and saved identity, paced RGB8 output | [Metadata](../src/transport/wled_info.rs), [transport](../src/transport/wled.rs), [integration tests](../tests/wled_pipeline.rs) | Physical output unverified. UDP submission has no delivery acknowledgment. |
| Home Assistant | LAN server discovery, HTTP(S) light discovery, protected token, capability-aware whole-light commands, at most 1 Hz with dedup | [Transport](../src/transport/home_assistant.rs), [capabilities](../src/devices/home_assistant.rs), [binding tests](../tests/home_assistant_bindings.rs), [worker tests](../src/runtime/network_ha_tests.rs) | Physical output unverified. The response records service submission. |
| Alice pilot | Yandex ID, supported lamp selection, on/off and brightness controls, optional scene brightness | [Editor implementation](../src/ui/windows/alice.rs), [scene commands](../src/ui/windows/alice/scene_apply_slice.rs) | Physical output unverified. |
| BLE | Legacy 20/153 profiles and Surplife E1. The E1 path validates the model and reported single-segment point count before sending frames. | [Connection limits](universal-connections.md), [protocol](surplife-e1-pixels.md), [BLE transport](../src/transport/ble.rs) | On 13 November 2026, marker 0 lit one physical LED on one 153-point Surplife E1 in a pre-integration probe. Native capability handshake, other counts and other controllers require separate acceptance. [Observation](validation/surplife-153.json) |
| LCD | Thermaltake-family packet path, media composition and temperature overlays | [LCD module](../src/lcd), [protocol provenance](../src/lcd/fixtures/protocol-provenance.md) | JPEG acknowledgments and MI00 temperature checked on one [TT 264A:233C](validation/windows-local-kit.json) on 9 November 2026 at `6839f196`. Visible pixels and overlay appearance were outside that check. |
| Selected native RGB | Skydimo, Fusion2, ENE and Valkyrie protocol implementations | [Transports and fixtures](../src/transport), [native adapters](../src/runtime/native.rs) | Compatibility is model- and firmware-specific. Per-device acceptance is pending. |
| Windows Dynamic Lighting / LampArray | Planned | Direct adapter pending | — |

On 9 November 2026, the packaged Windows build at `76e91606b992` completed a 327-second full-kit run covering editor close and reopen, all seven output counters, and normal tray exit with restoration. The [revision-specific application record](validation/windows-full-kit-20261109.json) includes its resource sample and limits. Visible colors and LCD pixels were outside that run.

## What counts as support

Record the exact model, hardware revision, firmware, OS, connection mode and backend. Use these evidence levels for each operation.

1. Implemented protocol and parser behavior.
2. Tests with fixtures or a simulated server.
3. An accessible setup and activation path in the application.
4. A physical device check, with observable results and limitations.

A device report should say which operations were checked, including discovery, static color, animated frames, stopping, reconnecting and returning ownership.

## Output boundaries

- Prismestra can open with an empty map or any combination of supported outputs. First run adds detected compatible devices and skips BLE scanning when Windows reports no Bluetooth radio. Saved bindings remain when devices become unavailable. Home Assistant and WLED use configured endpoints. Local USB, PC and Bluetooth outputs can work without Wi-Fi or internet access. [First-run tests](../src/app/first_run.rs) · [Windows radio detection](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/guid-bthport-device-interface)
- The OpenRGB adapter requires SDK6. SDK inventory requests read the controller descriptions. Starting the managed backend can run hardware probes before Apply. Activating a binding selects Direct mode. Limits and topology handling are documented in its [adapter](../src/transport/openrgb.rs), [SDK patches](../vendor/openrgb2/LOCAL-CHANGES.md) and [managed discovery notes](openrgb-component-verification.md#physical-acceptance).
- Virtual controllers are excluded. The same physical identity cannot be activated through multiple SDK addresses. Identical ambiguous metadata on separate servers is conservatively rejected until the physical namespace can be distinguished. A full controller needs a complete point map; synthetic fallback positions are not physical calibration.
- WLED can discover advertised LAN controllers or query an explicit endpoint, read configured LED count and save identity. Verified bindings recheck identity/count before DDP activation; legacy explicit DDP-only bindings remain supported. There is no remote confirmation of visible pixels.
- Home Assistant sends slower commands to whole lights. Tokens belong in local credential storage, outside portable scenes.
- Home Assistant keys are shared by lights on the same canonical server endpoint and stored in [Windows Credential Manager](../src/credentials_windows.rs). Removing one light preserves the server key. After changing a key, Apply creates a new worker and reads it again. Missing credentials or server rejection can be reported after previous outputs have drained; Return is an explicit recovery action.
- After a light has been bound, a temporary REST failure keeps the worker in Connecting while it retries. It checks the same entity's state and capabilities before submitting the latest scene color. Retry delays are 1, 5, 15, then 30 seconds, with longer waits when HA supplies `Retry-After`. Invalid credentials and other permanent errors use the normal failure path. A successful POST still confirms service submission only. [HA worker](../src/runtime/network.rs)
- Prismestra reads temperatures without changing fan or pump settings.

Device reports are welcome through the [device report form](https://github.com/376east/prismestra/issues/new?template=device.yml). For a Surplife E1 strip, see the [BLE acceptance steps and report fields](ble-device-acceptance.md).
