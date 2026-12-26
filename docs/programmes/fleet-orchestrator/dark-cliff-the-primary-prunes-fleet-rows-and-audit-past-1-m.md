+++
type = "task"
mode = "afk"
status = "open"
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
