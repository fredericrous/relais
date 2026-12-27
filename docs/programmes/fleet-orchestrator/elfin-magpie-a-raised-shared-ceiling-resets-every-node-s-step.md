+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: `budget.json` records the figure the day's step was judged against; a higher figure read from the shared row makes the node measure its step again at its next tick.

- `budget::raised_from` (`crates/greenlift-programme/src/programme/budget.rs`) tells a raise: a figure from the
  shared row, above the one recorded the same day. A node's own figure (environment, local files, week's pace)
  is never a raise. `step_budget` and `tick_measured` (`crates/greenlift/src/cli/orchestrator.rs`) act on it.
- The step falls only as far as the spend earns against the new figure. On a subscription node only a raise for
  today counts, and the 5-hour window's step still holds.
- The two-node test is `a_ceiling_a_peer_raised_for_today_returns_a_downshifted_node_to_its_full_step`.
- Plan: `docs/plans/2026-12-27-raised-ceiling-resets-steps.md`.
- No relais run of it ended accepted: `run-6639c6202f098-84d9` ran out of budget and the `verify` run
  `run-6639da69f6325-cfa1` was cancelled after the full suite hit its 30 min limit, neither on a test of this change.
  The focused suites pass on the rebased code; the full suite runs on the merge to main.
