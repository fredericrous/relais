+++
type = "task"
mode = "afk"
status = "open"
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
