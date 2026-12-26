+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# Repair red main: test (windows-latest) since 15ead87d8

## Question

Main has been red since 15ead87d81 (merge of PR #1491). The red job is
`test (windows-latest)`. Failing run:
https://github.com/greenharness/greenlift/actions/runs/51998076691 (CI,
conclusion `failure`). The same run also shows `test (ubuntu-latest)` as a
failure. The windows job is the one this ticket owns. Why does
`test (windows-latest)` fail at that commit, and what turns main green?

## Look at

- `gh run view 51998076691 --repo greenharness/greenlift --log-failed` for the
  `test (windows-latest)` job: the test name, the assertion or panic, and the
  file and line.
- The diff of 15ead87d8 (PR #1491) against its parent, for what first reached
  the Windows test.
- Whether `test (ubuntu-latest)` in the same run is a separate failure. If it
  is, file its own ticket and do not fold it in here.

## Answer looks like

A PR that makes `test (windows-latest)` pass on main, with the cause named from
the failed-job log. The job `conclusion` is read from the run, not from
`--exit-status`. If the job is a flake, its own ticket is filed.
