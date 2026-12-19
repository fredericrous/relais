---
status: done
branch: prog/homelab-offload/t44-actor-usage-out-of-actor
repos: [relais]
ticket: relais:homelab-offload/t44-actor-usage-out-of-actor
plan-id: p-01MA5NGT1V4AVHJ0F9FK2ADDQR
---
# Usage leaves an actor through the shared counter, not its ledger

## Review panel

👉 **Decide:** none — approve if a counter-based path with a fake-primary test is enough for this ticket.
📍 relais · 2 phases · next: Phase 1. Panel: backend, rust, architect, po, tui, unix (sonnet).
**Changed by review:** test now writes rows in both ledgers; verification names its test; residual misses stated.
**Verdicts:** 4 approve-with-changes, 2 approve, backend round 2 approve-with-changes; 4 carried (day window unproven, loss unmeasured, profile reasons, picture none); words 175 → 284.

## Goal

Decide how an actor's spend reaches the laptop before the actor is deleted
(an-t05): push ledger rows, or keep per-node ledgers and sum them for the
Destination's spend cap (t03). Pick one path and pin it with a test.

## Phases

### Phase 1: the test

Files: `crates/relais/src/shared_state/node.rs`.

Take the second path: per-node ledgers stay, and the cap reads the shared
counter (`shared_state = "external"`, an-t10), which every node's settle
already feeds (`book_unmanaged_spend`). No ledger-row push: nothing in relais
publishes rows today, and a row's `run_id` has no run on the laptop. The test `two_nodes_with_their_own_ledgers_share_one_day_for_the_cap` records
a usage row in each node's ledger (300 laptop, 450 actor), books both through
`book_unmanaged_spend` into one `FakeState`, deletes the actor's ledger, and
asserts the laptop's `daily_spent` reads 750 while a ledger alone reads 300.
It covers the `SharedState` contract and the unmanaged settle path; the fake
ignores `day_start`, and the coordinator path is covered by the conformance
suite.

### Phase 2: the resolution

Files: `docs/programmes/homelab-offload/t44-actor-usage-out-of-actor.md`.

The Resolution records the path, why rows are not pushed, the test as
evidence, and the accepted residual loss: settles the primary refused or that
waited past a day (`docs/shared-state.md`) live only in the actor's ledger,
and per-run rows die with it. The 5% counter-versus-ledger check stays the
trigger to revisit.

## Verification

`cargo test -p relais --lib two_nodes_with_their_own_ledgers_share_one_day_for_the_cap` reports 1 passed.

## Non-goals

No ledger-row push, no schema change, no homelab change. Not solved here: the orchestrator's daily ceiling misses sessions that run in an actor (ticket follow-up 2); a real actor with a conforming primary is unproven (follow-up 1).

## Code review
- relais: none — one test plus a docs resolution, no production code; backend and lang:rust reviewed the first tree and left only low or carried items


## Full reviews (reference)

backend r1/r2, rust, architect, po: approve-with-changes (findings applied or carried above); tui, unix: approve, no findings.

<!-- panel: repos=relais reviewers=backend,language,architect,po,tui,unix body-sha=78d26f32f80c -->
