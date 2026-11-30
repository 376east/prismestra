# Historical installation-bound cooling journal

This checkpoint describes the earlier `InstallationJournalSession` cooling owner prototype. Its implementation and named tests are absent from the current tree. The current product leaves cooling to the existing cooling application. [Product status](../../../docs/status.md)

The prototype took a validated owner and a handle to the checked machine store. It used the installation ID for scope and compared the reported boot stamp before opening transport or creating the journal. The stamp established consistency between the supplied metadata. Driver quiescence and permission to access hardware required separate checks.

The parent authenticated the exact child and verified its Hello role, owner, target, channel order, scope and boot stamp. It derived the journal filename from the connection fingerprint and kept its handles until the host dropped. The resource catalog rejected a second claim for the same device, including a claim for fewer channels. The claim, marker and initial snapshot were durable before Accepted. Later communication failures left these files in place. The child entry used the existing Hello/Accepted handshake. The role, context and claim formats used versions 7, 3 and 4 respectively.

## Prototype checks

The earlier run recorded four passing tests using owned hidden child processes, local pipes and files. It injected the root installation and security checks. The local receipt was `work/installation-entry-ack-tests.out`.

- The NVIDIA example acknowledged a simulated capture after the durable write. It kept the original 37% value, capture, context, marker and exact child-exit observation. The handles closed after host drop and the files remained.
- The ITE example recorded header IDs 0, 3 and 5 and the exact target without opening a bus.
- Injected scope and a duplicate installation claim were rejected before acceptance. Existing claim and snapshot bytes were preserved.
- Empty or duplicate selections and an unavailable or changed boot stamp were rejected before transport or file creation.

The checkpoint exercised the shared handshake and parent entry. An independently opened privileged root on the child side, UAC, cross-user access, native device ownership, driver quiescence and signed-driver recovery were outside its scope.

## Windows long-path regression

The first capture test hit Windows error 3 because the temporary `.save-PID-counter` path exceeded `MAX_PATH`. Rust had already created the 253-character destination path. The raw `MoveFileExW` call needed the extended prefix. The local failure and passing receipts were `work/installation-entry-targeted-2.out`, `work/installation-entry-targeted-3.out` and `work/installation-entry-ack-tests.out`.

`storage::replace` uses an absolute path with the extended disk or UNC prefix and preserves existing verbatim paths. Its regression test covers new and existing destinations over 260 characters, a verbatim path, and a locked destination whose original bytes survive while the temporary file is deleted. Network shares, volume GUID mounts, failure after kernel commit and the separate earlier access-denied error were outside that test's scope. [Storage code and regression test](../../storage.rs) · [Rust absolute paths](https://doc.rust-lang.org/std/path/fn.absolute.html) · [MoveFileExW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefileexw)
