# Startup and recovery acceptance

Use a real Windows sign-in to check that Prismestra restores a saved scene while existing cooling and monitoring software keeps running. Record startup and physical output separately. [Verification status](status.md)

## Helper ownership clock

The helper uses active Windows time so a five-second lease can survive sleep. Windows QPC includes standby and hibernation, and UTC timestamps can change with the wall clock. [Windows clock behavior](https://learn.microsoft.com/en-us/windows/win32/sysinfo/acquiring-high-resolution-time-stamps#low-level-hardware-clock-characteristics)

Request, status, cancel and pause controls now require `version: 2` and `clock_domain: "windows-unbiased-interrupt-ms-v1"`. `timestamp_ms` in request/status is boot-relative **active** milliseconds from `QueryUnbiasedInterruptTime / 10000`. It is not Unix time. This API excludes sleep/hibernation and UTC adjustments. [Microsoft API](https://learn.microsoft.com/en-us/windows/win32/api/realtimeapiset/nf-realtimeapiset-queryunbiasedinterrupttime).

The helper deadline is the heartbeat's absolute active timestamp plus five seconds. Rereading an unchanged or unavailable request never renews it. Future timestamps, overflow, clock-query errors, mixed versions and wrong clock domains fail closed. PID, process creation time, executable path, nonce, exclusive client lock, endpoint ownership and matching cancellation remain required. Process identity still rejects pre-reboot files; a clock-domain tag is not authorization on its own.

The portable `backend-task.json` reference and native core-startup acknowledgements use version 1. The native portable owner and helper use version 2 for the controls described above. Keep matching owner and helper versions when restoring a portable backup. Windows Setup handles the installed product's tasks. [Portable task compatibility](managed-openrgb.md#administrator-access) · [Installed permissions](windows-installer.md)

## Diagnostic history

The installed `state/first-run-status.json` snapshot contains `process_id` and the decimal string `process_creation_filetime` (or null if unavailable). `cancellation_reason` names the first guard or lifecycle event that interrupted startup discovery. It stays null when shutdown follows completed discovery. `intent.desired` is the current runtime's desired state, and `intent.origins` identifies where each group's value came from. `manual`, `tray_stop` and `schedule` mean the value changed in that runtime. `journal` means the runtime loaded the value and carries no attribution from an earlier runtime. `default` means no journal was loaded. The snapshot contains no command payload and is updated in place.

After validating the owner and acquiring the managed backend, the helper records lifecycle transitions in `state/backend-events.json`. It retains up to 32 events and 16 KiB. Each event records the relevant process IDs, a short summary and a UTC timestamp for troubleshooting. The record survives a launcher reopening its separate stderr file.

Only state changes and stop/drain reasons are recorded, not every render tick. Record failures cannot stop lighting or weaken ownership checks. Malformed/oversized history is preserved rather than overwritten. The size is bounded; filesystem latency is not guaranteed bounded. A draining event means the helper is about to release its owned manager, not proof of successful cleanup or child exit. Those require actual child-exit/log receipts.

The installed helper uses the protected outbox for its bootstrap offer, then carries heartbeat, readiness, Pause and Exit over the authenticated local pipe. Its bounded state writer still queues `backend_state` transitions in the outbox. The separate Windows Application queue reports IPC admission, commands, loss and one continuous readiness window per session. The private and portable helper still uses synchronous heartbeat and status files and retains its file-based lifecycle history.

## Acceptance gates

### Late LCD availability

The resident coordinator subscribes to Windows HID interface notifications independently of the editor window. It watches only whole interface paths from the committed LCD output plan. Subscription precedes the initial read-only interface enumeration; callbacks arriving during that enumeration take precedence over its snapshot. Target changes and enumeration run outside the coordinator lock. The callback only updates bounded notification state: it does not open devices, issue reports or reset USB ports. Registration is released outside the callback. [Microsoft notification contract](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_register_notification).

The return of a bound interface renews that LCD's finite 1/5/15-second recovery sequence. Other interfaces and duplicate arrivals do not renew it. An initial presence snapshot does not renew an already ready worker. A genuine removal/arrival retains one recovery credit if the old handle has not reported its I/O failure yet; the ready worker is not restarted just because a notification arrived. Stop, suspension, configuration transitions and the old owner's unreleased lease retain their existing guards. Reopening still verifies the exact target and HID descriptor; ASCII case differences in the same Windows symbolic path do not select a different device.

LCD recovery starts once Windows can enumerate the bound interface. Device-descriptor failures such as Windows Code 43 need separate diagnosis. Test physical unplug and reconnect with a working LCD interface in addition to the software notification tests.

- Deterministic cases cover sleep and UTC changes independently from advancing active time, expired/unreadable heartbeats, failed clock APIs and mixed protocol controls. They do not certify an actual sleep/resume or reboot.
- Existing discovery/late-inventory tests must keep independent outputs alive while an initially busy resource is deferred and later becomes available. Do not add a second competing discovery loop or change foreign startup order.
- Install the final checked package with its matching launcher; preserve saved scene, bindings, sensors, draft and backend configuration. Restart only owned processes.
- On an actual new boot/sign-in, capture boot time, owned process identities, saved-scene output, required controller inventory and advancing instrumented RAM writes over at least five minutes. Keep existing cooling programs unchanged and verify their process/settings continuity during observation.
- Test editor closure and actual sleep/resume separately at an agreed time. Do not label configured Hz or successful SDK writes as measured optical FPS.

There is no general permission to stop foreign programs or release/bypass their synchronization objects. A live foreign owner must release its own mutex; an abandoned object and a currently owned object are distinct states. Mid-scan contention and synchronous kernel calls retain their documented limits. [Windows ownership semantics](https://learn.microsoft.com/en-us/windows/win32/sync/mutex-objects), [component limits](openrgb-component-verification.md).
