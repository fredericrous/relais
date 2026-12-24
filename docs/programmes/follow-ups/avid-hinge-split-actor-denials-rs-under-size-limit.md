+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# split actor_denials.rs under size limit

## Question

From azure-shore (PR #1333): `crates/relais/src/actor_denials.rs` is 323 lines
against the `greenspotter-size-tree` limit of 300. The gate only warns. Split
the file or add a waiver.

## Look at

- `crates/relais/src/actor_denials.rs`.

## Answer looks like

The file is under the limit, or a waiver names it; `greenspotter-size-tree`
no longer warns on it.
