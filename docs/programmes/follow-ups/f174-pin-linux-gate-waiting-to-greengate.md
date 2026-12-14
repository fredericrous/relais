+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais", "greengate"]
+++
# relais pins `linux_gate_waiting` against greengate's copy of the text

## Question

Filed from t42's Resolution. greengate prints t40's waiting-gate place lines from hand-copied string literals (greengate `cluster/detached/collect.rs` `linux_place_line`), and relais's `Placement::linux_gate_waiting` has no production caller. Nothing fails if either copy drifts. Should greengate expose the two strings as a public function that a relais test pins `linux_gate_waiting` against (or the reverse), or move the strings to a crate both depend on?

## Look at

- relais `crates/greenlift-ledger/src/placement.rs` `linux_gate_waiting` and its tests.
- greengate `crates/greengate-runtime/src/cluster/detached/collect.rs` `linux_place_line`.
- `harness.tool-boundaries`: relais takes greengate's crates, not the reverse.

## Answer looks like

A decision and the smallest change that makes a drift in either copy fail a test, or a reason to leave it.
