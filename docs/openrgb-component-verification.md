# PC backend component

Windows Setup includes a private headless OpenRGB component. Use `source-lock.json` and `dependency-lock.json` from the matching revision. The component archive includes them in `build/`, and the repository keeps them in `components/openrgb/`. [Verified status](status.md)

## Source and selected features

The standalone engine is [Nexus openrgb-headless at 6bf7d9f5](https://github.com/hello-nexus/openrgb-headless/tree/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43), derived from OpenRGB. The Git submodule at `components/openrgb/upstream` and `components/openrgb/source-lock.json` pin the same upstream revision. The source lock also records the exact hash of the Prismestra patch. The component uses this engine without the Nexus AGPL workspace and service code.

Build with `CONFIG+=prismestra_pc_backend`. This excludes the entire Philips Hue controller, hueplusplus sources and three mbedTLS link inputs. The vendored [hueplusplus license is LGPLv3](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/dependencies/hueplusplus-1.2.0/LICENSE), [mbedTLS 3.2.1 is Apache-2.0](https://github.com/Mbed-TLS/mbedtls/blob/v3.2.1/LICENSE), and the engine includes GPL-2.0-only controller files. Do not treat that full combination as automatically GPLv2-compatible. The PC variant keeps home-lighting integration in the application's separate adapters. This boundary check is not a complete dependency redistribution audit.

The variant also removes the unconditional detached Windows timer-resolution worker. It does not request a permanent 0.5 ms timer period on the application's behalf. Cooling extensions from the donor are not used by the Prismestra client.

## Busy shared bus

Before creating I2C buses, Windows discovery attempts the existing shared SMBus mutex for at most 100 ms. If busy, USB/HID discovery continues and the existing discovery thread retries the unopened bus phase after 1/2/5/15/30/60 seconds, capped at 60. No extra timeout thread, foreign-process restart or unowned mutex release is used.

Actual PawnIO transfers use owned guards. Failed/timed-out acquisition never reaches the driver call. Discovery shares a 100 ms aggregate mutex-wait budget and stops attempting further bus transfers after contention/cancellation. Normal output uses a separate 100 ms per-transfer limit; this is not a whole-frame latency guarantee. Legacy `shared_smbus_access=false` is explicitly ignored with a warning: this variant always coordinates shared bus access.

If contention begins after discovery has already created buses/controllers, the pass becomes **Partial**. It is not automatically rerun, because the upstream registration API has no deduplication guarantee. An explicit rescan in standalone OpenRGB performs cleanup on the discovery owner before rebuilding the inventory. The installed lighting-only server uses the [owned stop and resume sequence](managed-openrgb.md#coexistence-with-other-software) to start a fresh scan. Synchronous kernel/driver calls remain outside the mutex wait bound. A hung IOCTL is not solved by this patch.

## Local patch boundaries

| Area | Reason and verification | Condition for removing the local change |
| --- | --- | --- |
| PC build and timing | `OpenRGB.pro` selects the packaged PC component. Startup code scopes its Windows timing adjustment to the running backend. The bundle check verifies the selected inputs and native dependencies. | Upstream exports the same component features and timing lifetime, and the same cold-build and bundle checks pass. |
| Shared SMBus | Detection and PawnIO changes coordinate access with other owners and bound contention. The component exercises the deferred I2C policy and the no-hardware smoke. | Upstream supplies equivalent shared ownership, bounded waits and cancellation, verified with existing cooling software on the affected hardware. |
| Restricted SDK and saved geometry | The SDK allowlist restricts the local runtime to version 6 and its lighting commands. Profile loading validates saved geometry before applying sizes. Protocol fixtures cover stale identity, malformed geometry and conflicting modes. | Upstream provides equivalent SDK permissions and geometry validation, with the same rejection and recovery tests. |
| Owned process lifetime | The parent pipe and cooperative stop give the application a bounded way to release the component it started. The component smoke checks shutdown and the managed integration checks ownership before reuse. | Upstream offers the same verifiable lifecycle for the owned process and passes the shutdown and recovery checks. |

## Zone operations

Managed health probes, discovery, channel reads and output connections check the Windows TCP table for the server side of the exact connected socket before the first SDK request. The row must match both addresses and ports and resolve to the owned backend PID. A failed check closes the socket before SDK negotiation. The Rust client exposes this check without changing the C++ backend. Explicit SDK endpoints outside the managed backend keep their existing connection policy. [TCP owner tables](https://learn.microsoft.com/en-us/windows/desktop/api/iphlpapi/nf-iphlpapi-getextendedtcptable) · [Rust SDK adapter](../vendor/openrgb2/LOCAL-CHANGES.md)

Discovery and recovery read SDK 6 descriptions independently. A complete response and matching successful ACK allow a description error to be reported for one controller while distinct healthy controllers remain usable. A matching partial identity or an unreadable identity prevents establishing ownership. Initial setup also checks native HID and COM paths before automatically mapping a controller. A transport failure or inventory reset requires a new connection.

Prismestra can read empty manual channels and use the already configured output of a partly configured controller after explicit setup. Automatic discovery keeps partly configured controllers pending. The restricted SDK smoke checks that commands 1000 and 1051 are rejected on fresh connections and after SDK 6 RGB-only negotiation. Loopback checks cover inventory invalidation and SDK 6 topology notifications for a specific controller, including layout changes that keep the same LED count. An output whose description was invalidated requires a fresh connection and binding. Independent output connections for other controllers can continue.

- **ResizeZone (1000)** requires exclusive ownership of the whole controller, a fresh physical identity and topology check, and a readback after both the operation and a managed restart. SDK 6 acknowledges request processing. Verification must account for mutation before a lost response and controller list changes while resolving an ID.
- **UpdateZoneLEDs (1051)** changes the zone's SDK color buffer and invokes the controller-specific write. Some pinned drivers, including Skydimo Serial, implement it by writing the whole controller. Selection requires verified behavior for the participating channels, including mode changes, a reconnect and unchanged output in unselected channels. [SDK dispatcher](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/NetworkServer.cpp#L3631) · [Skydimo Serial](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/Controllers/SkydimoSerialController/RGBController_SkydimoSerial.cpp#L149)

The Rust SDK loopback tests exercise both requests against an isolated peer. For Resize, the peer applies the new geometry and closes before the ACK. The application reads the same controller by identity, refuses the old map and sends frames only after a fresh binding. The selected-zone test verifies one exact `1051` request and propagation of a rejection ACK. Managed authorization, persistent hardware geometry and isolation of unselected physical LEDs require their own acceptance.


## Physical acceptance

Use the retained Setup candidate and its [verified provenance receipt](releasing.md#prepare-the-promotion-record). Match the installed manifest, application and backend hashes to that receipt before each run. Start the resident from the Start menu or let Windows start it at sign-in. Verify the unelevated process in the ordinary user's session is running with `--installed` or `--installed --autostart`. Record the running image paths, process IDs and creation times for the resident and its owned backend. Record Setup elevation separately. Record the Windows build, hardware model and revision, firmware if available, and the physical controller or connector used. Keep serial numbers, machine paths, account details and raw captures in the private stand record. [Historical observation collector](https://github.com/376east/prismestra/blob/ff279870cccebd3364efc66a9a883f2f2846f5a7/scripts/installer/setup_client_observations.ps1)

For a bound controller on the already running managed backend, **ARGB channels** in the editor can read its current channels without starting the backend or changing mode. The reader checks the backend and listener around the read and verifies the connected socket before sending SDK requests. Use the staged discovery workflow only when the test calls for Find. It can start the backend, which may touch physical outputs before any Apply. After any reconnect or restart, record the new owner and freshly read map. [Managed channel reader](../src/ui/windows/modern/argb_channels.rs) · [Discovery ownership](../src/app/runtime/managed_backend.rs)

### Required release observations

Use the exact Setup candidate when running the physical scenarios below. Keep the operator's measurements with each report. [Windows diagnostics](releasing.md#extended-windows-diagnostics) · [Historical acceptance records](https://github.com/376east/prismestra/blob/ff279870cccebd3364efc66a9a883f2f2846f5a7/docs/releasing.md#historical-acceptance-records)

Add a top-level `physical_observations` object with JSON boolean values. Every report includes `ordinary_installed_resident_observed` and the scenario keys listed below. A schema 1 record contains these values and the original report digest. Record `true` after observing the action and result on the exact candidate. A failed or missing observation leaves that scenario open.

| Report | What to observe | Keys in `physical_observations` |
| --- | --- | --- |
| `direct-before-sdk-find-and-apply` | Start with visible direct output. Observe its ownership through Find and Apply, and check an independent output keeps advancing. | `direct_output_visible_before_find`, `find_preserved_direct_owner`, `apply_preserved_direct_owner`, `independent_output_continued` |
| `sdk-before-direct-retirement-and-restart` | Start with visible SDK output. Try direct while SDK still owns the path. Repeat after a resident restart with retirement still pending. Observe direct output after verified retirement. | `sdk_output_visible_before_handoff`, `direct_blocked_until_sdk_retired`, `direct_blocked_after_restart_with_sdk_retirement_pending`, `direct_output_visible_after_verified_retirement` |
| `pending-handoff-cancel-and-timeout` | Exercise cancel and timeout separately. Check the previous owner and observe the independent output during both attempts. | `cancel_preserved_previous_owner`, `timeout_preserved_previous_owner`, `independent_output_continued` |
| `same-dimm-two-paths` | Identify the physical DIMM through an independent slot or module observation. Present both paths. Verify one writer, visible light on the intended module and continued cooling. | `same_physical_dimm_identified_independently`, `one_writer_enforced`, `dimm_output_visible`, `cooling_unchanged` |
| `supported-openrgb-reconnect` | Observe loss of a supported controller on its original path. After reconnect, verify the same physical controller and compare a fresh map with the saved mapping. Watch a changing frame sequence reach that controller. | `output_unavailable_during_disconnect`, `same_physical_controller_verified_after_reconnect`, `layout_verified_after_reconnect`, `output_visible_after_reconnect` |
| `physical-output-after-sign-in` | Reboot and sign in normally. Check the resident starts and the saved scene is visible before opening the editor. Confirm cooling continues. | `normal_sign_in_started_resident`, `saved_scene_visible_without_opening_editor`, `cooling_unchanged` |

Use visible light as the physical observation and keep SDK acknowledgements and frame counters alongside it. Keep the original report and supporting observations with the exact candidate.

### Admission for Resize and selected zones

The normal SDK in the retained candidate restricts Resize and selected-zone writes. Keep admission evidence for these capabilities separate from the required release observations. Use an explicitly authorized candidate path and retain its exact hashes when testing either write.

The protected zone-size configuration restores declared sizes during discovery, before the controller joins the full inventory. A live Resize needs an exclusive owner of the controller's output, a fresh identity and map check, and readback of the applied size. The upstream SDK sends its acknowledgement after calling Resize and requesting a configuration save. Read back the size separately, including after a lost reply and restart. [Detection order](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/DetectionManager.cpp#L493-L514) · [Resize handler](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/NetworkServer.cpp#L3107-L3164)

A selected-zone request updates a zone buffer and calls the driver's zone-write method. Some implementations write the whole controller. Check that neighboring channels keep their output through discovery, Direct mode, frame writes, Stop and restart before admitting selected-zone output. [SDK zone write](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/NetworkServer.cpp#L3677-L3728) · [Skydimo zone method](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/Controllers/SkydimoSerialController/RGBController_SkydimoSerial.cpp#L149-L157)

- **Resize on SK0410 and a second manual ARGB controller.** Start with an empty manual zone before Binding. The pinned SK0410 entry starts empty and has a 300 LED maximum. Use the second controller to cover an empty manual header alongside an already lighting built-in LED, such as LED_C. Record each zone's order, offset, LED count and allowed size range before the change. Verify exclusive ownership and drain the old controller output before issuing Resize. Exercise a lost reply after applying Resize. Read back the same physical controller and map before allowing new frames, then repeat the readback after restart. Record the visible LED count and the active neighbor in each phase. [Pinned SK0410 descriptor](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/Controllers/SkydimoSerialController/SkydimoSerialController.cpp#L49)
- **Selected zones on Fusion2.** Observe both ARGB headers and LED_C before discovery, after discovery, after entering Direct, during a changing pattern on the chosen zone, after Stop and after restart. Record the unselected zones at every phase. The pinned controller initialization can disable LampArray and reset the controller. The controller-wide mode update calls the whole-controller LED update. [Controller initialization](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/Controllers/GigabyteRGBFusion2USBController/GigabyteRGBFusion2USBController.cpp#L79-L94) · [Mode update](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/Controllers/GigabyteRGBFusion2USBController/RGBController_GigabyteRGBFusion2USB.cpp#L1726-L1729)
- **Legacy ENE migration.** Independently identify the DIMM and slot, repeat the match after a cold start, check visible output, then exercise restoring the previous configuration. The SDK location is the bus location plus the address. Keep the compatible direct path until the same physical module is confirmed with the supported alternative. [Pinned ENE location](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/Controllers/ENESMBusController/ENESMBusController.cpp#L321-L330)

## Build and inspect

From the Prismestra Git checkout, fetch the backend source before building a Windows candidate locally:

```text
git submodule update --init --depth 1 -- components/openrgb/upstream
```

The candidate builder verifies the committed Git submodule pin and copies the pinned Git objects to a fresh build checkout. It applies the lock's patch there and verifies the resulting diff byte for byte. For a manual component build, apply `components/openrgb/prismestra-pc.patch` in a fresh checkout at the pinned revision and run `git add --intent-to-add --all` before exporting the diff. The Setup installer bundles the compiled backend and requires no Git checkout.

The candidate builder downloads the archive for the pinned OpenRGB commit and the dependency source archives from their upstream projects. It checks the size and SHA-256 of each archive before packaging. The source bundle includes those archives, patches, licenses and build recipes. The Rust SDK client uses the [locally patched crates.io package](../vendor/openrgb2/LOCAL-CHANGES.md).

`python scripts/components/build_openrgb.py` accepts `--source-root`, `--build-root`, `--qt-root` (directory containing `bin/qmake.exe`), `--jom`, `--vsdevcmd` and optional `--jobs`. Supply `--msvc-toolset` and `--windows-sdk` together to select an exact toolchain. The recipe runs qmake and jom directly, creates temporary short paths and takes an exclusive build-directory lock. Qt/qmake is a build tool. The produced component must have no Qt imports.

The recipe disables qmake's dependency scan and forces all objects with jom `/A`. This avoids the observed Qt 6.8.3 dependency-scanner failure without permitting stale objects after a header change. Keep stdout/stderr logs for the actual final build.

The PC hardware path keeps a balanced 1 ms `timeBeginPeriod` request until device cleanup finishes. The PC build omits the upstream worker that repeatedly requests 0.5 ms. The timer adjustment applies from Windows build 19041 onward and only when discovery is enabled. The process's prior power-throttling policy is saved, only the timer-resolution-ignore bit is disabled, and the policy is restored afterward. API failures are logged and leave default waits. This preserves existing drivers' short protocol delays; see [cadence evidence and limitations](output-cadence.md).

The release directory needs the EXE, three driver/user-mode DLLs, six PawnIO modules and any imported MSVC runtime files. Do not install a kernel driver as part of these verification scripts. Runtime staging, licenses and corresponding dependency source are separate gates.

The HIDAPI and PawnIOLib builds use the sources and Windows toolchain in `components/openrgb/dependency-lock.json`. The PawnIO recipe builds only the user-mode library. The static verifier checks its AMD64 image, imports and 18 named exports. The bundle records the new DLL's SHA-256 and the cache checks the exported API again on restore. Preserve the BSD-style HIDAPI notices, LGPL2.1 PawnIOLib text, source archives and build recipes with the redistributed component.

For standalone dependency builds from extracted archives, use `python scripts/components/build_openrgb_dependencies.py --help`. Verify the archive digests against the dependency lock before extracting. The candidate builder applies the pinned overlays and verifies the resulting dependencies as part of the full component build.

When the HIDAPI entry pins a local patch, check the unchanged upstream archive and patch SHA-256 separately. Extract into a fresh directory, then run `git apply --check` and `git apply` with that patch before building. The component archive carries the upstream archive under `source/`, the overlay under `build/`, and the matching BSD notice under `licenses/`. The dependency lock pins the resulting DLL separately. An OpenRGB source revision alone cannot authorize an older HIDAPI build.

The Windows 2022 cold build applies the HIDAPI patch, builds with `/Brepro` and checks the DLL against its pinned SHA-256. It copies libusb and the PawnIO modules from the pinned OpenRGB checkout and stages the CRT from the selected Visual Studio installation. [HIDAPI build recipe](../scripts/components/build_hidapi.py) · [Dependency lock](../components/openrgb/dependency-lock.json)

The candidate builder reads MSVC `14.44.35207` and Windows SDK `10.0.26100.0` from the HIDAPI entry in the dependency lock for the OpenRGB executable and DLL builds. The cache key fingerprints the tools and CRT from that selection. The PawnIOLib recipe also verifies its own toolchain pins.

```text
python scripts/components/verify_openrgb_component.py --source-root SOURCE --release-dir RELEASE --source-lock components/openrgb/source-lock.json --dependency-lock components/openrgb/dependency-lock.json --output audit.json
python scripts/components/test_verify_openrgb_component.py
```

The static gate checks the exact source revision/exported patch, fixed file allowlist, source-copy hashes, AMD64 PE imports, missing non-OS dependencies and Qt rejection. An explicit source lock acknowledges an exact derivative; it does not prove independent review, source-to-binary correspondence, signing, license approval or hardware behavior.

## Actual SDK smoke without hardware

### Optional cooperative shutdown

Managed configuration accepts `graceful_shutdown: true` only for a pinned component implementing `PRISMESTRA_PARENT_PIPE=1`. It defaults to false for existing external backends. The manager supplies a private anonymous stdin pipe and clears inherited opt-in for legacy launches. Closing its write end requests normal server stop and cleanup; a retained child gets up to 30 seconds to exit before the manager terminates it. Cold discovery previously took longer than the old three-second grace period. Job containment still handles owner crashes. No public SDK shutdown command is added.

The Windows PC component preserves that pipe instead of attaching/reopening console input, and detects EOF without a blocking observer thread. EOF requests terminal detection cancellation before `ServiceShutdown` waits for discovery. A sticky ownership-loss flag prevents queued detection work from reopening I2C; ordinary SDK abort while the owner pipe remains open is not made terminal. Teardown stays serialized on the discovery owner. Already-running detector/kernel calls can continue. Upstream optional service-shutdown profiles remain honored; enablement can therefore write an exit lighting state. Device initialization, cleanup or synchronous kernel IOCTLs may exceed even the longer grace period. Forced termination can still abandon shared mutex ownership. Do not claim that cooperative shutdown cures a mutex already held by another living process.

`test_parent_pipe.py --exe COMPONENT_EXE --sha256 COMPONENT_SHA --artifacts NEW_DIRECTORY` checks actual EOF after readiness, early EOF, legacy behavior and invalid input with detection disabled, isolated config and owned-child cleanup. It complements the Rust real-child EOF/fallback/owner-crash tests; it does not establish hardware cleanup, clean Windows or optical acceptance.

First build the Rust library test executable with `cargo test --locked --lib --no-run`. Use its actual emitted filename and SHA256, and the component's SHA256:

```text
python scripts/components/test_actual_openrgb.py --exe COMPONENT_EXE --sha256 COMPONENT_SHA --client-test-exe RUST_TEST_EXE --client-test-sha256 TEST_SHA --artifacts NEW_DIRECTORY
```

This starts only a hash-pinned child with `--nodetect`, `--noautoconnect`, isolated APPDATA/config and a private loopback port. Windows listener ownership is checked before the exact prebuilt Rust test runs. A zero-test result fails the gate. The harness closes its own server; it does not leave a Cargo/compiler process tree behind. Windows process/socket observation must be available to the harness.

The actual client negotiates protocol 6, reads empty inventory twice per session and reconnects three times. Empty inventory is intentional. Direct frames, device-list notifications, real discovery and hardware recovery need separate acceptance. The `DeferredI2CPolicyTest.cpp` stand uses the real guard/admission/phase helpers and private mutexes; its simulated independent-work counter is not evidence of actual HID or DetectionManager scheduling.

On 15 November 2026, RAM output recovered after a controlled SMBus hold and release. An earlier trial waited more than 140 seconds. A later app restart left RAM deferred while two HID controllers recovered. FanControl held the shared mutex at the time, and inspection of its BlackSharp 1.2.2.0 dependency found that the guard skipped release after `WAIT_ABANDONED`. Thread-stack inspection was unavailable, so the original hold remains unexplained. [Historical validation receipt](validation/headless-component-20261115.json) · [BlackSharp mutex code](https://github.com/Blacktempel/BlackSharp/blob/5186aacd01e7283c60b9dd2b99c2d648015ead75/BlackSharp.Core/Interop/Windows/Mutexes/WorldMutex.cs) · [Windows mutex behavior](https://learn.microsoft.com/en-us/windows/win32/sync/mutex-objects)
