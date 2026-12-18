---
status: done
branch: prog/homelab-offload/t44-actor-usage-out-of-actor
repos: [relais]
ticket: relais:homelab-offload/t44-actor-usage-out-of-actor
---
# Usage leaves an actor through the shared counter, not its ledger

## Goal

Decide how an actor's spend reaches the laptop before the actor is deleted
(an-t05): push ledger rows, or keep per-node ledgers and sum them for the
Destination's spend cap (t03). Pick one path and pin it with a test.

## Steps

1. Take the second path: per-node ledgers stay, and the cap reads the shared
   counter (`shared_state = "external"`, an-t10), which every node's settle
   already feeds (`node::book_unmanaged_spend`, the coordinator's settles).
   No ledger-row push is built: nothing in relais publishes rows today
   (`publish` has no caller), and a row's `run_id` has no run on the laptop.
2. Add a test in `shared_state/node.rs`: two nodes with two ledgers settle
   into one primary; the laptop's `daily_spent` reads the sum with the
   actor's ledger deleted, and a ledger alone sees none of it.
3. Write the ticket's Resolution.

## Verification

`cargo test -p relais --lib daily_spent`.
