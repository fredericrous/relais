+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# drive eprintln calls prefix every line of multi-line text

## Question

Filed from the leftovers of [brief-toad](brief-toad-driven-slugs-prefixes-every-line-of-a-load-error.md) (PR #1676, low, a reading of the code, not reproduced).

The other `eprintln!("greenlift: {}: {line}", self.slug)` calls in the drive (`start.rs`, `steps.rs`, `runs.rs`, `bump_waits.rs`, `main_red/guard.rs`) may leave later lines of a multi-line text unprefixed. Not checked. Find which can span lines and route them through `prefixed`.

## Look at

- `crates/relais/src/cli/programme/drive/`: `start.rs`, `steps.rs`, `runs.rs`, `bump_waits.rs`, `main_red/guard.rs`.

## Answer looks like

A test with a multi-line text reads the lines printed: every one starts with `greenlift: `, or the ticket shows by test that the text is one line on that path.
