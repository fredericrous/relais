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

## Handoff

2026-12-27, held: the code is complete, no relais run of it ended accepted.

- Done: plan, implementation, two-node tests and docs are committed on this branch; every review seat
  approves the tree. Plan: `docs/plans/2026-12-27-raised-ceiling-resets-steps.md`.
- `run-6639c6202f098-84d9` ended `budget_exhausted`. Attempt 1 went red only on
  `closing_the_terminal_ends_the_viewer_within_a_second`, the flake dainty-foal (follow-ups) holds.
  Attempt 2 ran out of its work budget inside the full `cargo test`, with no failed test.
- `run-6639da69f6325-cfa1` (a `verify` of that candidate) hit the check's 30 min limit in the same suite, with no
  failed test, and was cancelled while it queued for a second try.
- Observed by hand on the final code: `cli::orchestrator` 49 passed, clippy clean. Before the review
  fixes: `greenlift-programme budget` 46, `fleet_ceiling` 24 passed.
- Next: rebase, set the plan to `status: done`, replace this section with the Resolution and
  `status = "closed"`, land, merge on green. No code is left to write.
