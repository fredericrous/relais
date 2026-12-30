+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: every `greenlift: ` line of the drive now carries its head, also when the message spans lines

Every drive site, not only the five files named, builds its stderr lines
through head functions in `cli/programme/drive/pass.rs`; no site was judged
"one line only". A test through the binary reads a two-line message with both
lines headed, and a source test refuses a `greenlift: ` literal outside those
functions. Plan: docs/plans/2026-12-30-drive-stderr-lines-prefixed.md. Run:
run-663d9f1c98fc8-b68 (accepted).

Not covered: lines printed during a drive by helpers outside `drive*`
(`cli/programme/capacity.rs`, `warn_unreadable_want`), and the command's own
top-level `greenlift: {e}` in `cli/mod.rs`.
