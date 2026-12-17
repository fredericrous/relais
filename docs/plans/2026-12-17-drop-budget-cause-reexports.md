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

1. Delete the `pub use` in `machine.rs` and `live_trial.rs`, and the two names
   from the `machine` re-export in `runner/mod.rs`.
2. Point `cli/replay.rs`, `live_trial.rs` and `machine.rs` at the route module;
   `runner/tests/budgets.rs` imports `BudgetCause` from it too.
3. `cargo fmt`, `cargo check --workspace --tests`, clippy and the runner tests.

## Code review

- relais: none — imports move, no behaviour changes

## Verification

- `cargo check --workspace --tests`: finishes with no warning.
- `git grep` for the old paths (`machine::BudgetCause`, `live_trial::budget_rule_of_recipe`):
  no match.
- Clippy and the runner tests run in the pre-push gate (the host queue was
  full); the change moves imports only.
