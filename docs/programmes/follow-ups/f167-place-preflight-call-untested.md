+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: three tests pin preflight's placement call (root records, child does not, a failed write does not fail the run).

Yes, a test covers it, in `runner/tests/placement.rs`, through real runs:
`a_root_run_records_its_place_at_preflight`,
`a_package_run_records_no_place_of_its_own` (a decomposed run's two child runs
leave no row) and `a_failed_placement_write_does_not_fail_the_run` (an
aborting trigger on `run_placements`; the run is still accepted). The first
two skip on non-unix, where no load average exists. No production code changed.
