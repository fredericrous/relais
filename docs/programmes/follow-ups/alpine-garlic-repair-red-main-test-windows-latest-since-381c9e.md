+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repairs_main = true
repos = ["relais"]
+++
# repair red main: test (windows-latest) since 381c9ed36

## Question


Main CI is red on repository relais (remote greenharness/greenlift) since
381c9ed36. Red job: `test (windows-latest)`. Failing run:
https://github.com/greenharness/greenlift/actions/runs/52621827867 (sha 381c9ed365).
Find why the job fails on Windows and repair it so main goes green.

## Look at

- `gh run view 52621827867 --log-failed` for the failing step of `test (windows-latest)`.
- The changes merged at 381c9ed36 and after, for Windows-specific paths, line endings or shell use.

## Answer looks like

A merged PR after which `test (windows-latest)` on main reads `conclusion: success`
explicitly, or a ticket naming the cause if it cannot be fixed here.
