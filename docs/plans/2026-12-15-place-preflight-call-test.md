---
status: approved
ticket: relais:follow-ups/f167-place-preflight-call-untested
---
# Test the preflight call that records a run's place

## Goal

Tests fail if preflight records a place for a package (child) run, stops
recording one for a root run, or lets a failed placement write fail the run.

## Steps

1. Add `runner/tests/placement.rs`: a root run leaves one `run_placements`
   row; a decomposed run's two child runs leave none; a trigger that aborts
   the insert still ends the run `Accepted` with no row.
2. Close the ticket with a Resolution naming the tests.

## Verification

- `cargo test -p relais --lib runner::tests::placement`: 3 passed.
