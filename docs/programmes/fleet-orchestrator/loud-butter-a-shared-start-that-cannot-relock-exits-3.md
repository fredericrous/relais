+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A shared start that cannot relock exits 3

## Question

On a shared primary, when `relais orchestrator start` cannot take the local
lock after it lifted the shared stop, it exits 1 while its help says 3, and it
does not say that a newer stop stayed in force. Return `run_again` (exit 3) in
the shared case and print the `still stopped` line. Low priority.

Filed by the fold of icy-deer (PR #1481), from its leftovers.

## Look at

- `crates/greenlift/src/cli/orchestrator.rs`: the second `orch::lock` in
  `start`.
- `crates/greenlift/src/shared_state/switch.rs` (`FleetSwitch`).

## Answer looks like

A test where a shared `start` loses the local lock after the lift exits 3 and
prints the `still stopped` line; local state is unchanged.
