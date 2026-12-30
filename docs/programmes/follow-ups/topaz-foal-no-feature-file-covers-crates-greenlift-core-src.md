+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# no feature file covers crates/greenlift-core/src/paths.rs

## Question

Filed from the leftovers of dusty-anvil's session (low). No feature file covers `crates/greenlift-core/src/paths.rs`, the module that names the state directories. Add or extend the feature file that owns it.

## Look at

- `crates/greenlift-core/src/paths.rs` and the repository's feature-file ownership checks (see [honest-hawk](honest-hawk-the-budget-account-has-no-feature-file-owner.md)).

## Answer looks like

A feature file owns `paths.rs`, and the ownership check passes.
