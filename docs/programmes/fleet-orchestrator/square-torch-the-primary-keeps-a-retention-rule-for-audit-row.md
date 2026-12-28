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

2026-12-28, phase 2 implemented, not reviewed, not merged.

- **Why it is held.** `run-663b1d9fa4c29-b71` ended `budget_exhausted`: its time ran
  out while the full suite was still compiling. `run-663b22554b5ad-ce3d` verified the
  same candidate and was accepted (`cargo test --workspace`).
- **Done.** The plan
  ([2026-12-28-ticketless-audit-expires](../../plans/2026-12-28-ticketless-audit-expires.md)),
  panel passed; the rule in `docs/shared-state.md`; in relais-fabric, on the branch of
  the same name, the pointer plan and `feat(primary): expire ticketless audit`.
- **Beyond the plan.** `prune.rs` now writes `(a.op || '') = ANY($2)`: the new index
  `audit_kind` drew Postgres into a slow plan and the backlog test timed out at times.
  It needs a Decision log line and the reviewer's eye.
- **Reported by the worker, not re-run.** A look over 1,000,000 newer rows takes about
  20 ms with `audit_kind` and `audit_pkey`; removing the newest rule, the ticket rule
  or the age test each fails a test.
- **Watch.** `hollow-locket` and `famed-cup` also change `crates/primary/src/lib.rs` in
  relais-fabric: rebase first. No other branch had a `0012` schema file on this date.
- **Next.** Record the results in the plan; run the implementation review of both trees
  (relais-fabric: backend, lang:rust); land relais-fabric, then relais with the
  Resolution. The image reaches the cluster with the next fabric release and homelab pin.
