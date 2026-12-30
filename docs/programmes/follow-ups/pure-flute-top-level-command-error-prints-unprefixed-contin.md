+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# top-level command error prints unprefixed continuation lines

## Question

Filed from the leftovers of [tiny-falcon](../fleet-orchestrator/tiny-falcon-drive-eprintln-calls-prefix-every-line-of-multi.md) (PR #1728, merged as 67cfa65db7; the Resolution's "Not covered" list, not reproduced).

The command's own top-level error print in `crates/relais/src/cli/mod.rs` writes `greenlift: {e}` once. A multi-line error leaves its later lines without the `greenlift: ` prefix. It is outside the drive, so it is filed here, not in the fleet-orchestrator map. Route it through the same per-line rule the drive uses, or show by test that the error is one line.

## Look at

- `crates/relais/src/cli/mod.rs`: the top-level `greenlift: {e}` print.
- `crates/relais/src/cli/programme/drive/pass.rs`: the head functions to reuse, if they fit outside the drive.

## Answer looks like

A binary test with a multi-line error reads the stderr lines: every one starts with `greenlift: `, or the ticket shows by test that the error is one line on that path.
