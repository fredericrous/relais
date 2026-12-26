+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# origin_project_mode treats a stopped read as unknown

## Question

Filed from the leftovers of [t60](t60-pass-loads-the-map-once.md)'s session (PR #1434). `origin_project_mode` (`crates/greenlift-programme/src/programme/load/source.rs`)
reads a git read that a signal stopped as `maintenance`, and resolves the
ref by name rather than by the id it already read. A stopped read should not
be taken as git's answer, as t60 made true elsewhere.

## Look at

- `load/source.rs`: `origin_project_mode`; t60's interrupted-read handling.

## Answer looks like

A merged change with a test: a stopped read yields an interrupted outcome,
not `maintenance`.
