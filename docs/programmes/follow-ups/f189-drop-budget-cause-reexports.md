+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Drop the budget-cause re-exports left by #1073

## Question

Filed from blue-factory t33's Resolution (2026-12-15, PR #1073), a tidy
carried, not built. #1073 moved `BudgetCause`, `is_arms`, `budget_cause_of`
and `budget_rule_of_recipe` into `greenlift-routing::route` and left the old
paths as re-exports: `live_trial::budget_rule_of_recipe` and
`machine::{BudgetCause, SUSPEND_THRESHOLD_MS}`. Move their callers to
`greenlift_routing::route` and remove the re-exports.

## Look at

- PR #1073;
- `crates/relais/src/runner/live_trial.rs`, `runner/machine.rs` and their
  callers (`git grep -n "budget_rule_of_recipe\|BudgetCause\|SUSPEND_THRESHOLD_MS"`).

## Answer looks like

No re-export of these names outside `greenlift-routing::route`, every
caller importing from there, and the workspace building and testing green.

## Resolution

gist: the three re-exports are gone; callers import from `greenlift_routing::route`.

`machine::{BudgetCause, SUSPEND_THRESHOLD_MS}` and
`live_trial::budget_rule_of_recipe` are removed, and `runner` no longer
re-exports the first two (only its tests import `BudgetCause`, under
`#[cfg(test)]`). `cli/replay.rs`, `machine.rs` and `live_trial.rs` use the route
module. The workspace checks with its tests, no warning.
