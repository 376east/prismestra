# Windows shell acceptance

Use a disposable Windows guest and a synthetic profile. Record the Windows build, Git revision, SHA-256 of Setup or the portable archive, and the launch path for each scenario. Keep the process and window traces with the result. The checker reads normalized evidence and leaves all Windows settings untouched.

| Scenario | Start the trace before | End the scenario after |
| --- | --- | --- |
| `setup` | Opening Setup | Installation completes and first launch returns its expected result |
| `portable` | Opening the shipped portable entry point | The editor opens and the synthetic scene is available |
| `logon` | Signing in to the test account | The installed app starts and restores the synthetic scene |
| `rgb-recovery` | Interrupting the simulated RGB receiver | The receiver gets the latest scene after recovery |
| `upgrade` | Running Setup over the pinned earlier release | The updated app can read the preserved profile and local bindings |
| `uninstall` | Launching the installed uninstaller | The uninstall receipt confirms the expected owned artifacts were removed |
| `legacy-migration` | Starting the equivalent legacy import path | The migration receipt completes and the target files match the fixture |

Capture process start and stop events, with executable names, parent PIDs and session IDs. Use `PID:start-filetime` from the captured start event as the trace identity, including when the same PID appears twice. Keep the separate Win32 creation FILETIME for matching a window or verifying an exit. Resolve the parent to the instance alive when the child started. Record the launcher or Setup as a product root, even if it is itself a shell. Register detached Task Scheduler launches and elevated helpers as separate product roots using the verified executable and the scenario's PID evidence. For an actual logon, collect process events from before sign-in and establish window coverage for the interactive desktop. A manually replayed command covers the launch path only. [Windows process start events](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/krnlprov/win32-processstarttrace) · [PID lifetime](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-process)

In each measured desktop, record visible console shows and windows already visible at the scenario boundary. A guest collector can use `SetWinEventHook` with a message loop and resolve the window owner with `GetWindowThreadProcessId`. Include both classic console windows and Windows Terminal windows. Keep unresolved visible console events in the evidence with a null process. Run a known short-lived shell and show a control console before and after the product interval to establish that both collectors report events. Mark the matching control false if a subscription failed, events were lost, the desktop was uncovered, or the positive control failed. [WinEvent hooks](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwineventhook) · [Console events](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/dnacc/console-accessibility)

Normalize one JSON file per scenario with `scenario`, `revision` (the full Git SHA), `artifact_sha256` (a lowercase SHA-256) and `controls`. The `controls` keys are `process_start_stop`, `visible_console`, and `full_scenario`. Include `product_roots` and `harness_roots` as process identity lists. Each `processes` entry has `id`, `parent` (identity or null), and `image`. Each `windows` entry has `process` (identity or null), `class`, and boolean `visible`. Retain only the process and window data needed for the test. Harness shells are recognized by ancestry, including when a shell launches a product root. A shell under a product root still counts against the product.

Every non-null parent must be present in the trace and refer to the current process instance at the child's start. If a parent cannot be resolved and the missing process affects coverage, set `process_start_stop` to false.

For process capture, copy the [historical collector](https://github.com/376east/prismestra/blob/ff279870cccebd3364efc66a9a883f2f2846f5a7/scripts/installer/capture_process_events.ps1) to an elevated PowerShell session's working directory in a disposable guest. Set the interval long enough for the planned scenario, wait for the capture-ready message, and perform the scenario from the intended desktop. The harness writes start and stop events plus a short `cmd.exe` control on each side of the measured interval. [CIM event capture](https://learn.microsoft.com/en-us/powershell/module/cimcmdlets/register-cimindicationevent)

```powershell
.\capture_process_events.ps1 -DisposableGuest -DurationSeconds 900 -OutputPath .\uninstall-processes.json
python scripts/normalize_process_events.py uninstall-processes.json --scenario uninstall --revision $commit --artifact-sha256 $artifactSha256 --product-root $productRoot --output uninstall-partial.json
```

Set `$commit` to the full Git SHA and `$artifactSha256` to the lowercase hash of the tested artifact. Set `$productRoot` to the observed launcher identity and repeat `--product-root` for each detached launch that applies. The normalizer writes a partial receipt. Add window observations and verify scenario coverage before using the result as a complete acceptance receipt.

Start the window observer on each measured desktop before the process interval. Allow time for an actual visible control console before and after the product action. The observer retains the desktop and session, the window class, and the window owner's PID and creation time when available. It does not collect window titles. The owner can be a console host or Terminal broker. Leave the owner unresolved in the acceptance receipt unless the evidence identifies the owning process instance in the trace. [Window ownership API](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowthreadprocessid)

```powershell
python scripts/capture_console_windows.py --disposable-guest --duration-seconds 1000 --output uninstall-windows.json
```

Pass `--window-capture uninstall-windows.json` to the process normalizer to include that desktop's observations. Automatic attribution requires an observed process with the same PID, Win32 creation FILETIME and session. A process that exits before the start event is read may lack its creation time. Its windows remain unattributed.

Use `--controlled-window-capture uninstall-windows.json uninstall-witnesses.json` to include the capture and verify both visible controls. Repeat either option for additional desktops. In the witness JSON, copy the capture's `desktop` object and select the two observed controls as `before` and `after`. For each control, copy `window`, `window_owner_pid`, `window_owner_created_filetime`, and `observed_filetime` from its observed show event. The normalizer requires distinct window identities and a matching show event on the specified side of the process interval. It includes the matching observations in `visible_control_observations`.

The receipt keeps observations made before and after the process interval in `window_boundary_context` for each desktop. This preserves startup and shutdown snapshots for review while keeping those observations outside the measured scenario. A window seen before the interval may have closed before the scenario began. The resulting receipt remains partial. Verify that every product desktop and scenario boundary was covered, including windows already visible when the scenario began, and review collector gaps before asserting full coverage.

For an expected Prismestra exit, keep the regular trace running. Set `$residentPid`, `$residentCreatedFiletime` and `$residentImage` from the verified launch receipt. Use the exact Win32 creation FILETIME and full executable path. Start a separate exit observation while the resident is alive and wait for its armed message before choosing **Exit** in the guest. The observer compares the identity on the opened handle and waits on that same handle. An identity mismatch, access failure, already-exited process or wait timeout produces no exit receipt. The WMI start-event timestamp is distinct from the Win32 creation FILETIME. [Windows process handles](https://learn.microsoft.com/en-us/windows/desktop/procthread/process-handles-and-identifiers) · [Win32 process times](https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes)

```powershell
python scripts/capture_console_windows.py --disposable-guest --duration-seconds 30 --output resident-exit.json --expect-pid $residentPid --expect-created-filetime $residentCreatedFiletime --expect-image $residentImage
```

Attach the receipt by adding `--process-exit-receipt resident-exit.json`, `--expect-exit-pid`, `--expect-exit-created-filetime` and `--expect-exit-image` to the normalizer command. Supply the three identity values from the verified launch receipt for this run. The normalizer adds `identified_process_exit` only if that identity matches the exit receipt and its armed and exit times fit the measured interval. Any missing start or stop in the general trace still leaves its control incomplete.

```powershell
python scripts/shell_acceptance.py evidence.json --scenario uninstall --revision $commit --artifact-sha256 $artifactSha256
```

Exit code `0` confirms the scenario on the expected artifact with complete controls. Exit code `1` reports a shell started by the product or a visible product console. Exit code `2` means evidence is invalid or incomplete, including an unattributed shell or visible console. Apply the same checker to the control release and the candidate for each applicable launch path. Record the exact source revision and hash of each tested artifact.
