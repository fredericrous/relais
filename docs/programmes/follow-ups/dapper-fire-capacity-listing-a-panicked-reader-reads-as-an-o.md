+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Capacity listing: a panicked reader reads as an open output, and the timeout paths have no test

## Question

Left over from t56 (#1396, merged 42d8684):
- The implementation review's finding 5 stays open: no live run of `relais programme capacity --json` is recorded in the plan.
- `.map_err(|_| ...)` at `crates/relais/src/cli/programme/capacity.rs:204` turns any receive error into `left its output open past ...s`, so a panicked reader thread reads as an open output.
- The cluster-listing timeout paths (`did not answer in ...s`, `left its output open`) have no test.

## Look at

- `crates/relais/src/cli/programme/capacity.rs:180-215`, the listing and its two timeouts.
- docs/plans/ for the t56 plan and its `## Implementation review`.

## Answer looks like

- The receive error tells a timeout from a disconnected (panicked) reader, and each says so.
- A test for each timeout path with a fake listing program that hangs, and one that keeps its output open.
- A live run of `relais programme capacity --json` is recorded in the t56 plan or this ticket's Resolution.
