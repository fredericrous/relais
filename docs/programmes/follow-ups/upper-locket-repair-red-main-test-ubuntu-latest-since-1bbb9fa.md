+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main test ubuntu-latest since 1bbb9fab1

## Question

Main has been red since 1bbb9fab12bbb70e0ebb557d93b9fd6a6eadfb41 (merge of PR
#1486). The red job is `test (ubuntu-latest)`. Failing run on main:
https://github.com/greenharness/greenlift/actions/runs/51987675408 (CI,
conclusion `failure`, head b314dc1d43a4bbb8fd2d57e5307dfb31c594fb1f); the failed
job is https://github.com/greenharness/greenlift/actions/runs/51987675408/job/160738589761.
The run on 1bbb9fab1 itself (run 51984856258) was `cancelled`, so the first
red result on this line is the later run. Why does `test (ubuntu-latest)` fail,
and what turns main green?

## Look at

- `gh run view 51987675408 --repo greenharness/greenlift --log-failed` for the
  failed job: the test name and the panic or assertion.
- The diff of 1bbb9fab1 (PR #1486) against its parent, and the later merges
  b460dc5d14 (PR #1484) and b314dc1d43 (PR #1487), for what first reached the
  Ubuntu test job, and whether it is a flake.

## Answer looks like

A PR that makes `test (ubuntu-latest)` pass on main, with the cause named from
the failed-job log. The job `conclusion` is read from the run, not from
`--exit-status`. If the failure is a flake, its own ticket is filed.
