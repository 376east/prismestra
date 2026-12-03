# Historical Windows shell acceptance evidence

The local evidence checker reads normalized traces from the earlier shell acceptance scenarios. Each result applies to the recorded Windows build, Git revision, artifact SHA-256 and launch path. Keep the process and window traces with the result. [Historical acceptance records](https://github.com/376east/prismestra/blob/ff279870cccebd3364efc66a9a883f2f2846f5a7/docs/releasing.md#historical-acceptance-records)

| Scenario | Start the trace before | End the scenario after |
| --- | --- | --- |
| `setup` | Opening Setup | Installation completes and first launch returns its expected result |
| `portable` | Opening the shipped portable entry point | The editor opens and the synthetic scene is available |
| `logon` | Signing in to the test account | The installed app starts and restores the synthetic scene |
| `rgb-recovery` | Interrupting the simulated RGB receiver | The receiver gets the latest scene after recovery |
| `upgrade` | Running Setup over the pinned earlier release | The updated app can read the preserved profile and local bindings |
| `uninstall` | Launching the installed uninstaller | The uninstall receipt confirms the expected owned artifacts were removed |
| `legacy-migration` | Starting the equivalent legacy import path | The migration receipt completes and the target files match the fixture |

The process trace records start and stop events with executable names, parent PIDs and session IDs. Use `PID:start-filetime` from the captured start event as the trace identity, including when the same PID appears twice. Keep the separate Win32 creation FILETIME for matching a window or verifying an exit. Resolve the parent to the instance alive when the child started. Record the launcher or Setup as a product root, even if it is itself a shell. Register detached Task Scheduler launches and elevated helpers as separate product roots using the verified executable and the scenario's PID evidence. For an actual logon, collect process events from before sign-in and establish window coverage for the interactive desktop. A manually replayed command covers the launch path only. [Windows process start events](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/krnlprov/win32-processstarttrace) · [PID lifetime](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-process)

Window observations cover visible console shows and windows already visible at the scenario boundary, including classic consoles and Windows Terminal. A null process marks an unresolved owner. The process and window controls depend on observations of a short-lived shell and a visible control console before and after the product interval. A failed subscription, lost events, uncovered desktop or missing positive control leaves the corresponding control false. [WinEvent hooks](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwineventhook) · [Console events](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/dnacc/console-accessibility)

Normalize one JSON file per scenario with `scenario`, `revision` (the full Git SHA), `artifact_sha256` (a lowercase SHA-256) and `controls`. The `controls` keys are `process_start_stop`, `visible_console`, and `full_scenario`. Include `product_roots` and `harness_roots` as process identity lists. Each `processes` entry has `id`, `parent` (identity or null), and `image`. Each `windows` entry has `process` (identity or null), `class`, and boolean `visible`. Retain only the process and window data needed for the test. Harness shells are recognized by ancestry, including when a shell launches a product root. A shell under a product root still counts against the product.

Every non-null parent must be present in the trace and refer to the current process instance at the child's start. If a parent cannot be resolved and the missing process affects coverage, set `process_start_stop` to false.

To review a saved process trace, pass it to the local normalizer with the tested artifact identifiers and the observed product root. Repeat `--product-root` for each detached launch in the trace. The normalizer produces a partial receipt until window coverage and scenario boundaries are established.

```text
python scripts/normalize_process_events.py uninstall-processes.json --scenario uninstall --revision COMMIT --artifact-sha256 ARTIFACT_SHA256 --product-root PRODUCT_ROOT --output uninstall-partial.json
```

A saved window capture identifies the desktop and session, window class and, when available, the PID and creation time of the console host or Terminal broker. Leave the owner unresolved unless the process trace identifies the same process instance. [Window ownership API](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowthreadprocessid)

Pass `--window-capture uninstall-windows.json` to the process normalizer to include that desktop's observations. Automatic attribution requires an observed process with the same PID, Win32 creation FILETIME and session. A process that exits before the start event is read may lack its creation time. Its windows remain unattributed.

Use `--controlled-window-capture uninstall-windows.json uninstall-witnesses.json` to include the capture and verify both visible controls. Repeat either option for additional desktops. In the witness JSON, copy the capture's `desktop` object and select the two observed controls as `before` and `after`. For each control, copy `window`, `window_owner_pid`, `window_owner_created_filetime`, and `observed_filetime` from its observed show event. The normalizer requires distinct window identities and a matching show event on the specified side of the process interval. It includes the matching observations in `visible_control_observations`.

The receipt keeps observations made before and after the process interval in `window_boundary_context` for each desktop. This preserves startup and shutdown snapshots for review while keeping those observations outside the measured scenario. A window seen before the interval may have closed before the scenario began. The resulting receipt remains partial. Verify that every product desktop and scenario boundary was covered, including windows already visible when the scenario began, and review collector gaps before asserting full coverage.

An exit receipt binds the observed exit to the PID, Win32 creation FILETIME and full executable path recorded at launch. The observer waits on the same handle it verified. An identity mismatch, access failure, already-exited process or wait timeout leaves the exit unverified. The WMI start-event timestamp and the Win32 creation FILETIME record different events. [Windows process handles](https://learn.microsoft.com/en-us/windows/desktop/procthread/process-handles-and-identifiers) · [Win32 process times](https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes)

Attach the receipt by adding `--process-exit-receipt resident-exit.json`, `--expect-exit-pid`, `--expect-exit-created-filetime` and `--expect-exit-image` to the normalizer command. Supply the three identity values from the verified launch receipt for this run. The normalizer adds `identified_process_exit` only if that identity matches the exit receipt and its armed and exit times fit the measured interval. Any missing start or stop in the general trace still leaves its control incomplete.

```text
python scripts/shell_acceptance.py evidence.json --scenario uninstall --revision COMMIT --artifact-sha256 ARTIFACT_SHA256
```

Add `--summary` to share the scenario, build identifiers, verdict and counts of violations and evidence gaps. The summary omits paths, process and window details, and input values in error messages. It uses the same exit codes as the detailed report.

Exit code `0` confirms the scenario on the expected artifact with complete controls. Exit code `1` reports a shell started by the product or a visible product console. Exit code `2` means evidence is invalid or incomplete, including an unattributed shell or visible console. Apply the same checker to the control release and the candidate for each applicable launch path. Record the exact source revision and hash of each tested artifact.
