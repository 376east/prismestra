# Autonomous RGB rendering

`runtime::Host` supports manual ticks for deterministic tests. `enable_autonomous` starts the `rgb-canvas` thread, which calls the same `Core::tick` with monotonic timestamps. Output workers retain their generation and sequence checks, latest-frame buffers, cancellation and endpoint leases. [Host](../../runtime/mod.rs) · [Autonomous loop](../../runtime/autonomous.rs) · [Output workers](../../runtime/output.rs)

- The Host shares the setup and canvas snapshot through `Arc`. The monitor preview still applies its mask to a separate buffer. The window can display an older view until it reads a new snapshot while outputs continue receiving frames.
- The Core mutex serializes short commands and rendering. Device I/O happens on the output workers. A CPU-heavy frame can delay a command for the duration of its render.
- The clock waits for the next scene or device deadline and skips missed periods. With no live outputs it waits for a signal, while manual ticks can still update the preview.
- Stop cancels and wakes the clock and stops its outputs. Drain waits for the render thread and the I/O owners. A blocked factory or driver keeps its endpoint lease until its owner exits. A later explicit attach can start a new clock.
- Render and wait failures are visible through `ClockStatus` and `Host::tick` and stop the outputs. A corrected setup or explicit attach can recover the clock.

Windows uses a private auto-reset event and a one-shot waitable timer. It requests high-resolution mode and falls back to a standard timer if the flag is rejected. `ClockStatus.high_resolution` reports the result. Windows 10 version 1803 introduced the flag. Relative due times are negative 100 ns units. The checkpoint below did not exercise fallback on an older Windows version. [Timer code](../../runtime/autonomous/wait.rs) · [CreateWaitableTimerExW](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw) · [SetWaitableTimerEx](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-setwaitabletimerex)

`Runtime::enable_autonomous_rgb` preserves the setting across document and output-plan changes and simulated power refresh. Interactive mode and software self-test enable it. A plain snapshot uses manual ticks. The [ambient feed](ambient-frame-feed.md) supplies frames directly, and the [runtime coordinator](runtime-coordinator.md) advances schedules and LCD temperatures without window ticks.

## Software checkpoint

Tests exercise frame progress without window ticks, renderer colors, mute and stop, the lease held by blocked I/O, recovery, configuration and simulated resume. The memory-backed cooling and sensor test checks that lighting replacement preserves their epochs, generations, owner/reader counts and restore/drop counts.

The [RGB cadence stand](../../../examples/rgb_cadence_stand.rs) used a 20-LED memory sink without Host, Runtime or window ticks. Over two seconds per setting, it submitted 25, 49, 60 and 144 frames/s at the corresponding requested rates. The 95th-percentile intervals were 40.272, 20.593, 17.023 and 7.058 ms. Windows granted high-resolution mode. The local receipt is `work/autonomous-cadence-final/report.json`. This checkpoint covers the memory sink on one PC. Native transport throughput, heavy scenes and CPU or RAM use were outside its scope.
