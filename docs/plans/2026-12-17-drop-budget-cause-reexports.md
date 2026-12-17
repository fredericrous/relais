---
status: done
branch: prog/follow-ups/f189-drop-budget-cause-reexports
repos: [relais]
ticket: relais:follow-ups/f189-drop-budget-cause-reexports
---
# Drop the budget-cause re-exports left by #1073

## Goal

#1073 moved `BudgetCause`, `SUSPEND_THRESHOLD_MS` and `budget_rule_of_recipe`
into `greenlift-routing::route` and left re-exports in `runner::machine`,
`runner::live_trial` and `runner`. Remove them; callers import from
`greenlift_routing::route`.

## Steps

1. Delete `pub use` in `machine.rs`, `live_trial.rs`; narrow `runner/mod.rs`
   to a test-only import (the runner tests use it through `super::*`).
2. Point `cli/replay.rs`, `live_trial.rs` and `machine.rs` at the route module.
3. `cargo fmt`, `cargo check --workspace --tests`, clippy and the runner tests.

## Code review

- backend
