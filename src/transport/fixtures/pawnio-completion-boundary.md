# Windows overlapped I/O completion

`windows_io::run_for` keeps the request buffers and `OVERLAPPED` in scope until Windows reports final completion. Before each wait it resets the manual-reset event and calls `GetOverlappedResult(FALSE)`. A completion before the result check is visible immediately. A later completion wakes the wait. `ERROR_IO_INCOMPLETE` and `ERROR_IO_PENDING` keep the request live. Timeout and cancellation call `CancelIoEx` and continue draining through the same completion check. [I/O helper](../windows_io.rs) · [Feature HID caller](../feature_hid_windows.rs) · [PawnIO caller](../pawnio_windows.rs)

The default deadline is 250 ms. `run_for` accepts 1 to 2,500 ms. A faulty driver can extend the wait during cancellation drain. The submission callback must return the immediate OS result, preserve the handle and event, and avoid panicking after submission.

The regression test `owned_pipe_early_event_requires_real_completion_or_cancellation_drain` signals the event early during a pending `TransactNamedPipe` on its own pipe. It covers a delayed 65-byte reply, timeout and active cancellation. The original targeted run reported seven passing tests in the local receipt `work/io-completion-targeted.out`. [Pipe test](../feature_hid_windows.rs)

## Historical static analysis of PawnIO.sys

The disk image examined was 85,344 bytes with SHA-256 `e19f274b9f3c917445bff19a80bbe2ee34a54995e62be50073122b20d86af900`. The static report `ev_cef421a146c5d5d287553a9a191a683f04b119a5b8bbfced0dcf00cc9c8400d0` identified 308 functions, 118 strings and 70 imports. Stripped names and six unresolved indirect jumps limit coverage. The checkpoint opened no driver device and executed no driver code.

On the inspected path, dispatcher `sub_140001250` calls execute wrapper `sub_14000a5e0` before `IofCompleteRequest`. The wrapper takes a fast mutex, maps the buffers, calls interpreter `sub_140007160`, releases the mappings and mutex, and returns. Static evidence IDs are `ev_6c578bef6970494365707002cb2e11aa0218f5504e629e968b5d902aedc42833` and `ev_b64abc3efaede913f8724d0431709069706f8c207934885bf656826f94d630af`.

The newer source snapshot is pinned to [PawnIO commit 9d52965](https://github.com/namazso/PawnIO/tree/9d52965895588b0ffa3703b72eec75ba19f4ccc0). In the inspected disk image, the dispatcher handles `0xA1B22004` as a DWORD read of a value incremented on CREATE and decremented on CLOSE. The newer source's version-query contract therefore cannot be assumed for that disk image.

The loaded image identity and the absence of later hardware activity across native callbacks remain unverified. The inspected dispatcher and completed IRP establish the request path only. Signed-driver recovery and cross-generation ownership require separate evidence.
