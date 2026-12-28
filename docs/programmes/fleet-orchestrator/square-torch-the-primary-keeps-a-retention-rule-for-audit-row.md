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

## Handoff

2026-12-28, implemented and tested, both branches pushed, no pull request, not merged.

- **Why it is held.** `run-663b1d9fa4c29-b71` ended `budget_exhausted`: its time ran
  out while the full suite was still compiling, and a run that ends so holds the ticket.
  `run-663b22554b5ad-ce3d` verified the same candidate and was accepted.
- **Done.** The [plan](../../plans/2026-12-28-ticketless-audit-expires.md) with its
  results and its implementation reviews; the rule in `docs/shared-state.md`; in
  relais-fabric, on the branch of the same name, the pointer plan and the expiry,
  rebased on `4d303ab`.
- **Look at.** `prune.rs` hides `op` from the new index; the plan's Decision log says why.
- **Next.** Land relais-fabric first (`famed-cup` also changes its
  `crates/primary/src/lib.rs`). Then write the Resolution here, close the ticket and
  land relais, whose `docs/shared-state.md` describes the expiry as in place.
- **After.** The image reaches the cluster with the next fabric release and homelab pin.
