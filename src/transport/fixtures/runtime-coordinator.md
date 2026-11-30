# Runtime coordinator and window thread

The coordinator advances the Runtime on its own `pc-coordinator` thread. Interactive mode and software self-test use the coordinator. A plain snapshot retains manual ticks. [Coordinator](../../app/runtime/coordinator.rs) · [Windows application](../../ui/windows.rs) · [Window client](../../ui/windows/runtime_client.rs)

- One mutex serializes Runtime ticks and commands. Commands get a process timestamp within the lock. Device calls run on their output or source workers. Window dialogs and reentrant coordinator commands run outside the lock.
- After a tick, the coordinator waits on a condition variable for up to 50 ms or until a command or stop. RGB has its own [render clock](autonomous-rgb-clock.md). A long journal write can delay the next coordinator tick or command.
- A persistence fault keeps the previous configuration until the user retries or cancels. A clock failure or panic stops owned outputs and rejects ordinary commands. Drain waits for the coordinator thread and applicable output and source owners. A blocked worker keeps its lease until it exits.
- The window draws from an owned `Arc<View>`. Document and temperature revisions are separate. Unchanged documents and samples can share their allocations with the previous view. The client reports a new background persistence failure once and continues to expose the fault for retry or cancellation. Opening a profile waits for the previous client to drain and preserves the previous coordinator mode.

## Software checkpoints

The [coordinator tests](../../app/runtime/tests/coordinator_tests.rs) cover scheduling across 10:00 Moscow time, sensor changes reaching the LCD intent, explicit retry after a persistence error, clock failure, a panicking command, immutable views and a blocked sensor retaining its lease after the coordinator thread exits. The temperature test checks the LCD intent produced by the Runtime.

An earlier run recorded 1,054 passing tests (985 unit and 69 integration), six ignored helpers, and passing all-target Clippy and binary build checks. The cooling prototype used a memory actuator. It tested source loss and restoration of the original 37% setting without issuing a new command while restore was pending. The prototype stand is absent from the current tree. The local receipts were `work/coordinator-safety-targeted.*` and `work/coordinator-accepted-tests.*`.

The subsequent window integration run recorded 1,058 passing tests (989 unit and 69 integration), six ignored helpers, and passing all-target Clippy and binary build checks. The local receipts were `work/coordinator-ui-verified-*` and `work/coordinator-ui-verified/results.json`. Off-screen Windows checks ran at 96 DPI in manual mode and at 144 DPI in background self-test mode. Both exited successfully with native outputs and discovery disabled. The background check observed progress for 160 ms without an App tick or message pump and exercised save, apply, cancellation, failure reporting, return and close. The earlier run exposed a stale document cache when changing scene or schedule and a dropped background persistence error. The corresponding regression tests cover the updated document revision and one-time error delivery.

An earlier full run failed a bundle font-size test after reusing a stale PID/counter directory. The test helper then began reserving a new directory with atomic creation and collision handling. The original local evidence is `work/coordinator-ui-fixture-reuse.json`.

These checkpoints cover software behavior and synthetic I/O. The RGB and capture workers can advance without the window. Sources that enter through the UI still depend on its polling path. The checks did not measure physical output, cross-process cooling recovery or CPU and RAM usage. [Source editor](../../ui/windows/sources.rs) · [Current product status](../../../docs/status.md)
