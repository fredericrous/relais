---
status: in-progress
branch: prog/homelab-offload/t49-orchestrator-ceiling-counts-actor-sessions
repos: [relais]
ticket: relais:homelab-offload/t49-orchestrator-ceiling-counts-actor-sessions
---
# The orchestrator's daily ceiling counts sessions run in an actor

## Goal

One source for an actor ticket session's cost in the daily ceiling: the
launcher's readback, the `total_cost_usd` of the session's result file that
the launcher writes at `launches/<session>.json`.

## Decision

Read the launcher's readback, not the shared counter (t44 follow-up 2).
The counter holds what relais runs settle (`book_unmanaged_spend`); a ticket
session is a `claude -p` whose cost the orchestrator measures from its
transcript, which an actor does not leave on this host. The counter carries
no session id, so adding it would count every run's settle again beside
the transcripts, and could not attribute a day's figure to the ceiling's
sessions. The result file names the session, carries its cost, and exists
on this host for every launcher that returns a result.

## Change

- `cli/orchestrator/actor.rs`: `actor_costs(launches_dir, actor sessions)`
  reads each actor launch's result file: cost in micro-USD and the file's
  finish time. No result yet, or no `total_cost_usd`, is unknown.
- `measure`: an actor session is not imported (it has no transcript here);
  its row takes the readback cost when the result finished within the sum's
  bound, 0 when earlier, and stays unknown (estimated like any launch) when
  there is no readback.

## Verification

Unit tests in `actor.rs` (parse, bounds, missing) and in `orchestrator.rs`: a
launch record with `actor = true` and a result of USD 30 trips the ceiling of
USD 25 (`orch::trips`); with no readback it is estimated, not counted at 0.
