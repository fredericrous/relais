+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the full greenlift suite on main at 4ebb1cac48 passes (the FailsToLaunch bool)

## Question

PR #1820 (greenlift, `test(drive): make the FailsToLaunch cut a bool`) merged to
main at `4ebb1cac48` with its focused checks only: `cargo test -p greenlift
drive::` (333 passed before and after), clippy and fmt. The full suite on main
was not run after the merge, so no test outside `drive::` has been seen to pass
on that commit. Check whether the full suite passes on main at `4ebb1cac48`. If
it fails, name the failing test and job and file it as a red-main follow-up.

## Look at

- The CI runs on the default branch of greenharness/greenlift for commit
  `4ebb1cac48` (read the run's `conclusion` explicitly).

## Answer looks like

A recorded result for the main run at `4ebb1cac48`: its run id and its
`conclusion`. If green, the ticket closes with that result in its Resolution.
If red, the failing test and job are named in the Resolution, and a follow-up
ticket names them.
