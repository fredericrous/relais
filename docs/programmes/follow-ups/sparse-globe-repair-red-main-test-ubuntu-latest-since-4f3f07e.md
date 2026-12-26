+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main test ubuntu-latest since 4f3f07e70

## Question

Main has been red since 4f3f07e703e6951728ad243c4d45e4427b7ae5c9 (merge of PR
#1475). The red job is `test (ubuntu-latest)`. Failing run:
https://github.com/fredericrous/relais/actions/runs/51941504590 (CI, conclusion
`failure`); the failed job is
https://github.com/fredericrous/relais/actions/runs/51941504590/job/160593063239.
Why does `test (ubuntu-latest)` fail at that commit, and what turns main green?

## Look at

- `gh run view 51941504590 --repo fredericrous/relais --log-failed` for the
  failed job: the test name and the panic or assertion.
- The diff of 4f3f07e70 (PR #1475) against its parent, for what first reached
  the Ubuntu test job, and whether it is a flake (the red main also covers
  later runs on b18ae50ca7, run 51945637147, which failed on
  `test (ubuntu-latest)` and `test (macos-15-intel)`).

## Answer looks like

A PR that makes `test (ubuntu-latest)` pass on main, with the cause named from
the failed-job log. The job `conclusion` is read from the run, not from
`--exit-status`. If the failure is a flake, its own ticket is filed.

