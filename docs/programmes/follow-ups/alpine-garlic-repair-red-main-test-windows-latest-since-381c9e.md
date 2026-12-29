+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: one test expected `programmes/p:` with a unix separator; it now joins the path.

The only Windows failure was `an_unreadable_map_s_note_is_said_when_no_map_is_missing`
(from bdfa9e7965): Windows prints `docs\programmes\p:`. The test now builds that
text with `Path::join`; no production code changed. Plan:
`docs/plans/2026-12-30-repair-windows-unreadable-map-note.md`.
