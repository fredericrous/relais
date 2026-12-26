+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# Repair red main: lint and test (windows-latest) since 20d075c5b

## Question

Main has been red since 20d075c5b3fdccf49824306045fa9ca95e828c83 (merge of PR
#1447). The red jobs are `lint (fmt, clippy -D warnings)` and
`test (windows-latest)`. Failing run:
https://github.com/fredericrous/relais/actions/runs/51909783249 (CI, conclusion
`failure`). The lint job is
https://github.com/fredericrous/relais/actions/runs/51909783249/job/160492238890
and the windows job is
https://github.com/fredericrous/relais/actions/runs/51909783249/job/160492313429.
Why do `cargo fmt --check` or `clippy -D warnings` and the Windows test fail at
that commit, and what turns main green?

## Look at

- `gh run view 51909783249 --repo fredericrous/relais --log-failed` for both
  failed jobs: the fmt or clippy diagnostic, and the test name and panic.
- The diff of 20d075c5b (PR #1447) against its parent, for what first reached
  the lint and the Windows test.

## Answer looks like

A PR that makes `lint (fmt, clippy -D warnings)` and `test (windows-latest)`
pass on main, with the cause named from the failed-job logs. The job
`conclusion` is read from the run, not from `--exit-status`. If one job is a
flake, its own ticket is filed.
