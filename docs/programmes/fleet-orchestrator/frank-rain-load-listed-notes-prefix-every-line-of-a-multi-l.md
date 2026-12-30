+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# load_listed notes prefix every line of a multi-line error

## Question

Filed from the leftovers of [brief-toad](brief-toad-driven-slugs-prefixes-every-line-of-a-load-error.md) (PR #1676, low, a reading of the code, not reproduced).

`load_listed` prints its notes as `greenlift: {note}`. A note holding a multi-line error leaves its later lines without the prefix, for every programme command that calls it. Reuse the `prefixed` helper of `drive/intake.rs`.

## Look at

- `crates/relais/src/cli/programme/check.rs`: `load_listed`.
- `crates/relais/src/cli/programme/drive/intake.rs`: `prefixed`.

## Answer looks like

A test with a multi-line text reads the lines printed: every one starts with `greenlift: `, or the ticket shows by test that the text is one line on that path.
