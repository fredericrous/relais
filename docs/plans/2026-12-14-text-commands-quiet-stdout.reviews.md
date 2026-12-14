# Full reviews: text commands write stdout quietly

## Round 1 (all approve-with-changes)

- backend (19k, 17 s): grep check unrunnable (accepted); control/isolation (accepted); /dev/full row (accepted); picture wording (rejected: low); settle path (accepted).
- lang:rust (27k, 33 s): grep check (accepted); hermetic test and control (accepted, no side effects to assert); /dev/full test (accepted); settle only on Accepted (accepted); latch test (rejected: f101's design).
- tui (17k, 18 s): grep check, control, /dev/full, settle coverage (all accepted).
- unix (19k, 21 s): grep check (accepted); mid-stream close (rejected: racy, f101 unit tests cover it); /dev/full (accepted); per-line flush (rejected: f101's design).

## Round 2

- backend: approve; low: confirm no `process::exit` in the nine files (checked: none).
- lang:rust: approve-with-changes; carried into implementation: control exit 0 may not hold for `doctor`/`learn last` (checked: all five exit 0 in a scratch); the `/dev/full` row runs on Linux CI only.
- tui: approve; low notes carried: control check by hand (done), exact-count assertion (the existing test asserts it).
- unix: approve.
