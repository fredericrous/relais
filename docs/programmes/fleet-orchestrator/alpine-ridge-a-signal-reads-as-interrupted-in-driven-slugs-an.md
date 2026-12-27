+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A signal reads as interrupted in driven_slugs and standing

## Question

Filed from the leftovers of [t60](t60-pass-loads-the-map-once.md)'s session (PR #1434). On a signal, `driven_slugs` (`drive/intake.rs`) prints an interrupted
line, and `standing` then says "stranded work not taken", which reads as a
fault rather than a stop. Make both report the interruption once and plainly.

## Look at

- `crates/relais/src/cli/programme/drive/intake.rs`: `driven_slugs`, `standing`.

## Answer looks like

A merged change with a test of the output on a signal.

## Resolution

gist: a drive stopped by a signal says `skipped: interrupted` and no fault-like line

A signal during the stranded reads of a map's pass now ends the pass as
skipped, `interrupted`: neither "stranded work not taken" nor git's
interrupted line is printed, no event is made and the finish loop stops. A
read that fails with no signal pending is said as before. Tests:
`crates/greenlift/tests/programme_drive.rs` (SIGINT and SIGTERM) and
`drive/intake/tests.rs`. Plan:
`docs/plans/2026-12-27-signal-reads-as-interrupted.md`, which lands in the
same PR.
