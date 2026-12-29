+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# Repair red main: test (windows-latest) since 512088582

## Question

Main has been red since 512088582 (5120885826af305f9fc914a2467d85d22c94f105,
merge of PR #1614). The red jobs on the failing CI run are `lint (fmt, clippy
-D warnings)`, `test (ubuntu-latest)` and `test (windows-latest)`. This ticket
owns `test (windows-latest)`. Failing run:
https://github.com/greenharness/greenlift/actions/runs/52532767583 (CI,
conclusion `failure`). The windows job is
https://github.com/greenharness/greenlift/actions/runs/52532767583/job/162530502020.
Why does `test (windows-latest)` fail at that commit, and what turns main green?

## Look at

- `gh run view 52532767583 --repo greenharness/greenlift --log-failed` for the
  `test (windows-latest)` job: the test name, the assertion or panic, and the
  file and line.
- The diff of 5120885826 (PR #1614) against its parent, for what first reached
  the Windows test.
- `lint` and `test (ubuntu-latest)` in the same run are separate failures. If
  they are still red on main, file their own tickets and do not fold them in
  here.

## Answer looks like

A PR that makes `test (windows-latest)` pass on main, with the cause named from
the failed-job log. The job `conclusion` is read from the run, not from
`--exit-status`. If the job is a flake, its own ticket is filed.
