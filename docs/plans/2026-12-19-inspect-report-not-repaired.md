---
status: approved
branch: prog/follow-ups/f216-inspect-run-repairs-after-report
repos: [relais]
ticket: relais:follow-ups/f216-inspect-run-repairs-after-report
---
# An inspect run ends on its report when its tree is the base's

## Goal

Keep an inspect run that delivered its report from being sent to repair by a
check result it cannot change. Run run-662cf913e8538-f761 reported in full;
its amont check then timed out (no exit, 20 min), a timeout is no verdict so
it was not in the base's failures, `new_failure_labels` counted it, and the
run went `repairing -> blocked (env_missing)`.

## Steps

1. In `runner/attempt.rs`, an inspection whose candidate is identical to the
   base has no check failures of its own: `failures` starts empty. The checks
   still run and ride on the receipt; the report is judged as before
   (`judge_inspection`, `empty_report`).
2. A runner test: an inspect run whose one check times out on the unchanged
   tree is accepted, enters no `repairing` state and dispatches one worker.

## Verification

- `cargo test -p relais an_inspect_report_is_not_repaired`: input, an inspect
  run with one check that times out on the unchanged tree; expected, accepted
  with the red check on the receipt, no `repairing`, one worker; actual, red
  on the old code (repaired), green with the change.

## Not doing

An inspect run still verifies a changed tree (a worker that wrote files) with
`new_failure_labels` against the base.

## Code review

backend
