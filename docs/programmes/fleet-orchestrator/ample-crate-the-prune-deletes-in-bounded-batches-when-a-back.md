+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais-fabric"]
+++
# The prune deletes in bounded batches when a backlog passes 1 s

## Question

dark-cliff's prune stops each statement at 1 s. A backlog too large to
delete within 1 s would roll back every time and never shrink. Delete in
bounded batches so each read makes progress, if such a backlog appears.

Filed by the fold of dark-cliff (its leftovers, 2026-12-27).

## Look at

- dark-cliff's Resolution ("The read still answers").
- relais-fabric `crates/primary/src/lib.rs` (the prune), `crates/primary/tests/prune.rs`.

## Answer looks like

A test on a real Postgres whose prunable backlog takes more than 1 s in one
statement: successive reads shrink it below 1 MB, and no read fails.
