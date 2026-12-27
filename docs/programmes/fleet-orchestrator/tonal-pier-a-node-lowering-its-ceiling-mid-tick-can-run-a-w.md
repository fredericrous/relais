+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a node lowering its ceiling mid-tick can run a wrong step until the next tick

## Question

If a node lowers its own ceiling with `start --every-day` while its tick is
running, its budget step can be wrong until the next tick corrects it. The
backend review of PR #1538 flagged this and it was kept as deliberate. Decide
whether the lag stays. Take the recommended option: keep the lag and document
it in the help and the plan, or re-measure the step at the lowering. Either way
the test pins the chosen behaviour. Low priority.

## Look at

- `crates/greenlift-programme/src/programme/budget.rs`: `budget::raised_from`.
- `crates/greenlift/src/cli/orchestrator.rs`: `step_budget` and `tick_measured`.
- `docs/plans/2026-12-27-raised-ceiling-resets-steps.md`: the deliberate lag.

## Answer looks like

The chosen behaviour is recorded in the plan and the ticket's Resolution
(`decided-by: agent (ADR-0080)`), with a test that fails if it changes. If the
recommendation is to re-measure at a lowering, the step is measured again when
the ceiling drops and the test shows the step after one tick.
