+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The preflight call that records a run's place has no test

## Question

Filed from t40's final answer (PR #1003). The helper that records a run's place (`run_placements`, schema v52) is tested, but nothing tests the call from preflight: that root runs record a place, that child runs record nothing, and that a failed write or an unreadable load still lets the run continue. Two reviewers raised this; it was carried as low.

Should a test cover the preflight call for a root run, a child run and a failed ledger write?

## Look at

- t40's Resolution: "Preflight records it for root runs only".
- The preflight call site and the placement helper in the relais crates.

## Answer looks like

Tests that fail if preflight records for a child run, or if a failed write fails the run. The Resolution names the test names.
