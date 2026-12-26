+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A raised shared ceiling resets every node's step

## Question

A node that has already downshifted keeps that budget step for the rest of the
day after another node raises the shared ceiling, because only the node
running `orchestrator start` resets its step. Make every node sharing the
primary drop back to its full step once the ceiling it reads is raised. Low
priority.

Filed by the fold of icy-deer (PR #1481), from its leftovers.

## Look at

- `crates/greenlift/src/shared_state/switch.rs` (`FleetSwitch`) and the tick's
  budget step.
- `docs/plans/2026-12-26-one-switch-and-ceiling.md`.

## Answer looks like

A test with two nodes: one downshifts, the other raises the ceiling, and the
first node's next pass runs at its full step.
