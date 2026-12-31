+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the full suite on greenlift main at 4ebb1cac48 is green: CI run 52958940868 ended `conclusion: success`, every job passed.

Read 2026-12-31 from the GitHub Actions API. No code changed.

- **Commit.** `4ebb1cac48160803701a36bedc3e02b53a96d558`, the merge of PR #1820
  (`test(drive): make the FailsToLaunch cut a bool`) on greenharness/greenlift
  `main`.
- **Run.** `CI` (event `push`, branch `main`), run id
  [52958940868](https://github.com/greenharness/greenlift/actions/runs/52958940868),
  attempt 1: `status: completed`, `conclusion: success`.
- **Jobs**, all `conclusion: success` on attempt 1: `test (ubuntu-latest)`,
  `test (macos-15-intel)`, `test (windows-latest)`, `main-tests`,
  `lint (fmt, clippy -D warnings)`, `msrv (the crate builds on the declared
  floor)`, `plugin (validate, test)`, `programmes (ticket ids are unique)`,
  `make audit (advisory, non-blocking)`, `mode`, `which platforms this run
  tests` and the three `sign attestations` jobs.
- The four `Rerun unstarted jobs` runs on the same commit ended `skipped`:
  no job was left unstarted.

Nothing red, so no red-main follow-up is filed.
