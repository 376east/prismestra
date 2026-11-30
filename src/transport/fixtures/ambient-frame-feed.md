# Ambient frames without window ticks

The capture worker publishes completed RGB arrays directly to the autonomous Host through a bounded latest-frame slot. The Runtime no longer copies every captured frame on a UI tick. [Capture worker](../../app/capture_worker.rs) · [Frame feed](../../runtime/frame_feed.rs) · [Autonomous Host](../../runtime/autonomous.rs)

## Frame lifetime

- One publisher owns a fixed generation. The reader shares the latest immutable snapshot and pixels through `Arc`. The slot rejects an unexpected route, wrong frame size, future timestamp or timestamp that moves backwards.
- The Host validates the Ambient role and LED count before binding. Replacing a feed disconnects its old reader. A missing, closed or stale route goes black independently of the other routes.
- The RGB clock enforces source freshness even if capture blocks. Stopping the worker or reaching a terminal error closes the slot. Drain still waits for the provider to return and release its lease.
- Rapid off/on commands discard results from polls that began before the route went inactive. Runtime commands update capture intent immediately through `Runtime::bump`. [Runtime](../../app/runtime.rs) · [Frame feed tests](../../runtime/frame_feed/tests.rs) · [Ambient runtime tests](../../app/runtime/ambient_feed_tests.rs)
- The capture worker waits for the controller's next source, output or freshness deadline. An independent periodic wakeup missed polls when the two schedules drifted out of phase. The snapshot reports whether the private Windows timer acquired high-resolution mode. [Controller](../../app/ambient.rs) · [Private timer](../../runtime/autonomous/wait.rs)

A freshness limit shorter than the capture period can create a black interval. The slot may coalesce intermediate frames, so the submission rate can exceed the rate of unique images.

## Software checkpoint

The development run recorded 1,049 passing Rust tests (980 unit and 69 integration), six ignored helpers, a passing all-target Clippy run with warnings denied and a successful binary build. Off-screen Windows UI checks at 96 and 144 DPI used software factories with native output and native discovery disabled. Local receipts were recorded under `work/frame-feed-final-*` and `work/frame-feed-ui-accepted/`.

The [ambient cadence stand](../../../examples/ambient_cadence_stand.rs) used synthetic images and a 150-LED memory sink. It observed the following rates over two-second windows. The local receipt is `work/ambient-cadence-accepted/report.json`.

| Requested rate (Hz) | Capture polls/s | RGB submissions/s | Color changes per window |
|---:|---:|---:|---:|
| 25 | 25 | 25 | 49 |
| 49 | 49 | 49 | 97 |
| 60 | 60 | 60 | 111 |
| 144 | 144 | 144 | 287 |

Both private timers obtained high-resolution mode. The clock stopped after drain, with zero native writes. The earlier `ambient-cadence-first` and `ambient-cadence-final` receipts used the superseded double cadence. This checkpoint covers the synthetic capture and memory sink on one PC. DXGI, USB, BLE, heavy scenes, resource use and physical results were outside its scope.
