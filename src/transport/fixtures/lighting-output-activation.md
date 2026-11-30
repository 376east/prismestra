# Explicit lighting activation in the native editor

For an isolated hardware stand, start the Windows binary with explicit portable, local and state paths.

```powershell
pc-control-ui.exe --project <portable-profile> --native-lighting <private-local.json> --state-dir <private-state-root>
```

This checkpoint did not run that command against physical devices. The installed editor also has managed startup and persisted local bindings. For ordinary use, see [portable launch](../../../docs/portable-launch.md), [device connections](../../../docs/universal-connections.md) and [installed startup](../../../docs/startup-recovery.md).

The local file uses the schema checked by [`lighting_outputs::Local`](../../app/lighting_outputs.rs). This example uses a synthetic BLE address and requires a compatible logical device named `door0` in the portable profile.

```json
{
  "version": 1,
  "devices": {
    "door0": { "type": "ble", "address": 73014444033 }
  },
  "monitors": { "monitors": [] },
  "door_brightness": 15
}
```

`Local::read` limits the file to 4 MiB and rejects duplicate fields, invalid versions or brightness, direct UNC/device paths and a reparse point at the file. A mapped drive or nested mount point may still resolve elsewhere. The schema uses the [device binding types](../../devices.rs) for HID, serial and ENE routes.

## Output path

- Preflight validates the portable document, local bindings and monitor names before the first worker starts. Factory failures are reported per output. The Runtime retains deferred RGB factories for retry, resume and reconfiguration. Native constructors run on owning worker threads. [Output plan](../../app/lighting_outputs.rs) · [Native factory](../../runtime/native.rs)
- Each TT LCD output builds a controller from the active configuration and asset store and opens the exact display interface. Cancellation is checked around the open. The liquid-temperature MI00 interface has a separate route. [LCD transport](../../lcd/hid_adapter.rs)
- Ambient sources bind to explicit Windows monitor names and capture on their own worker. The [ambient feed](ambient-frame-feed.md) updates the [RGB clock](autonomous-rgb-clock.md), while the [coordinator](runtime-coordinator.md) advances schedule and applicable LCD temperature state.
- The explicit launch uses a child `Lighting` state folder. Applying from the running editor preserves the current state, asset and journal roots. Sensor selection uses a separate configuration path. The current product leaves cooling to the existing cooling application. [Windows launch and option guards](../../ui/windows.rs)

`--snapshot` and `--selftest` reject `--native-lighting`. The option parser rejects a missing or repeated flag value. A malformed profile or binding fails preflight before replacing the active plan. [Connections Apply](../../ui/windows/connections.rs)

## Software checkpoint

The [output plan tests](../../app/lighting_outputs/tests.rs) take a 20-LED scene through the Runtime and an RGB worker into a memory sink, stop and drain it, check that missing bindings or a later factory error prevent any open, and verify strict local JSON handling and absence of binding data from the portable document. The Windows UI run used off-screen software factories and checked snapshot/activation option conflicts. The local receipts were `work/lighting-activation-ui-accepted/` and `work/lighting-activation-ui-test.py`.

This checkpoint covers binding validation, worker submission and shutdown. Device compatibility, physical output, cross-process ownership, unplug/replug and native transport cadence have separate evidence. [Current status](../../../docs/status.md)
