+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repairs_main = true
repos = ["relais"]
+++
# repair red main: test (ubuntu-latest) since 12d355195f

## Question

Main CI is red on repository relais (remote greenharness/greenlift) since
12d355195f. Red job: `test (ubuntu-latest)`. Failing run:
https://github.com/greenharness/greenlift/actions/runs/52890481938 (sha 12d355195f).
Find why the job fails on Ubuntu and repair it so main goes green.

## Look at

- `gh run view 52890481938 --log-failed` for the failing step of `test (ubuntu-latest)`.
- The changes merged at 12d355195f and after, for Linux-specific behaviour or flaky tests.

## Answer looks like

A merged PR after which `test (ubuntu-latest)` on main reads `conclusion: success`
explicitly, or a ticket naming the cause if it cannot be fixed here.
