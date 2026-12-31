+++
type = "task"
mode = "afk"
repairs_main = true
status = "open"
blocked_by = []
repos = ["relais"]
+++
# repair red main: test ubuntu-latest since 8d20b1c77

## Question

Main of relais has been red since 8d20b1c77. Red job: `test (ubuntu-latest)`.
Failing run: https://github.com/greenharness/greenlift/actions/runs/52904413270

## Look at
The failing `test (ubuntu-latest)` job log of the run above; the first failing test and the commit 8d20b1c77.

## Answer looks like
A merged PR that makes `test (ubuntu-latest)` pass on main again, with the cause named in the PR.
