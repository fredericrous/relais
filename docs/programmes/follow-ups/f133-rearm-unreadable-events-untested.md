+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# `rearm` has no test for an unreadable `events.json` in `skipped`

## Question

Filed from f86 (#865). The `rearm --json` envelope has a `skipped` list of
`{programme, reason}`, and a locked programme is pinned there with
`reason: "busy"`. But when a programme's `events.json` cannot be read, the
error text lands in `skipped` through the unchanged error arm, and no test
runs that path. So the envelope's error reason has no pinned shape, and a
later edit could drop the entry without a test failing.

Should `rearm` get a test that makes `events.json` unreadable and pins the
`skipped` entry (its `programme`, and a `reason` holding the error text), with
the exit code non-zero?

## Look at

- `crates/relais/src/cli/programme/` (the `rearm` handler and its `skipped`
  push, from #865).
- `crates/relais/tests/programme_drive.rs`, the envelope tests from #865 (the
  locked-skip test is the pattern to follow).

## Answer looks like

One test that makes a programme's `events.json` unreadable, runs `rearm --json`,
and parses the envelope: the programme is in `skipped` with a non-empty
`reason` and the exit code is non-zero.
