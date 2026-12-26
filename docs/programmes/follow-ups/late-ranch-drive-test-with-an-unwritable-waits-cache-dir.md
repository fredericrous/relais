+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Drive test with an unwritable waits cache dir

## Question

The implementation review of docile-stork (PR #1466) carried this finding
unfixed: no drive test runs with an unwritable `<state>/programme/waits/`
directory. The refresh path must then report `unknown (…)` on stderr and
keep the ticket waiting, never ready, and the drive pass must still print
its lines.

## Look at

- `crates/greenlift-programme/src/programme/waits.rs` (the cache write under
  the per-condition lock) and the drive pass that calls the refresh before
  `eligible()`.
- The existing drive tests for the waits feature, for the fake `gh` shim.

## Answer looks like

A drive test that makes the waits cache directory unwritable, runs a pass,
and asserts the ticket stays waiting with an `unknown` reason and is not
started.
