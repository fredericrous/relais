+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# actor-denials-over-size-tree-limit

## Question


Filed from azure-shore's final answer (PR #1333). `crates/relais/src/actor_denials.rs` is 323 lines against the `greenspotter-size-tree` limit of 300. The gate only warns.

## Look at

- `crates/relais/src/actor_denials.rs` and its tests; the size-tree waiver format (see f149).

## Answer looks like

The file is at most 300 lines, split along a seam its tests already exercise, with no behaviour change; or a waiver with a reason, if no split reads better.
