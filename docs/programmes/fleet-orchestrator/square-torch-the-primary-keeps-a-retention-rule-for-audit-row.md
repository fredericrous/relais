+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais-fabric"]
+++
# The primary keeps a retention rule for audit rows naming no ticket

## Question

dark-cliff's prune drops only audit behind folded tickets. Audit rows that
name no ticket (reads, node beats, day spend, seats, refusals) are never
pruned, so the primary's `audit` table still grows without bound. Choose and
build a retention rule for them that keeps what the kill switch, the spend
ceiling and a `resume` still read.

Filed by the fold of dark-cliff (its leftovers, 2026-12-27).

## Look at

- dark-cliff's Resolution ("Limits").
- relais-fabric `crates/primary/src/lib.rs`, `crates/primary/tests/prune.rs`.

## Answer looks like

A test on a real Postgres: ticketless audit older than the rule is removed,
the newest of each kind a reader needs survives, and `resume` and the spend
read answer as before.
