+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais-fabric", "relais"]
+++
# The primary prunes fleet rows and audit past 1 MB

## Question

The primary keeps every `fleet_row` and every `audit` row svelte-flock added,
and nothing removes them. Once a programme's answer (its rows and their audit)
passes 1 MB, prune what no live lease or open ticket needs: folded rows of
closed tickets and the audit behind them, keeping the newest audit of each
resource. Pruning must not grant a `resume` that the kept rows would refuse.

Filed by the fold of svelte-flock (its leftovers, 2026-12-26).

## Look at

- svelte-flock's Resolution; relais-fabric `crates/primary/src/lib.rs` and its
  migrations (the four fleet tables).
- relais `crates/relais/src/shared_state/fleet.rs`.

## Answer looks like

A conformance case against a real Postgres: a programme past 1 MB is pruned
below it, a live lease and an open ticket's row survive, and `resume` answers
as it did before the prune.

## Resolution

gist: past 1 MB, a `fleet_rows` read first drops records folded `DONE` a day ago and their older audit; lease rows stay, so `resume` answers as before.

decided-by: agent (ADR-0080); reopen: set status = "open" in this file.

- **What goes.** When a programme's leases, records and their audit pass 1,000,000
  bytes, the read drops each ticket record folded for a day or more whose report starts with
  `DONE` and whose lease is released or lapsed, and its audit except the newest row.
- **What stays.** Every `lease` row, open, held and `HELD` tickets, event records, and
  the audit of a resource that an event or a seat also uses. `resume` reads the lease
  row alone, so a prune cannot make it grant what it refused.
- **The read still answers.** Each statement stops at 1 s, a locked lease is
  skipped, and a failed prune rolls back and prints one line.
- **Proof.** `crates/primary/tests/prune.rs` in relais-fabric, on a real Postgres:
  a programme past 1 MB falls below it, the live lease and the open ticket's record
  survive, and every `resume` tried answers as on a second database never pruned.
- **Live.** relais-fabric #25 (`v0.124.0+fabric.5`) and homelab #2602, checked on
  2026-12-27. The live primary holds no fleet row yet, so no live prune has been seen.
- **Contract.** The writer of a `folded` record keeps its report, and a successful one
  starts with the bare word `DONE` ([shared-state](../../shared-state.md)).
- **Limits.** 1 MB is a trigger, not a bound. Audit rows that name no ticket (reads,
  beats, spend, seats, refusals) are not pruned, so `audit` as a whole still grows.
- **Roll back** by reverting homelab #2602 if the count of `lease` falls, or if two
  reads in a row of one programme print `prune … failed`.

Plan: [2026-12-27-primary-prunes-folded-rows](../../plans/2026-12-27-primary-prunes-folded-rows.md).
