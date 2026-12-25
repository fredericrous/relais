---
id: ADR-0024
status: accepted
decisions:
  - key: programme.start-asks-the-host
    choice: "every command that starts a ticket session takes a place under the host session cap - the drive walk for its own launches, `relais programme relaunch` before it claims, `relais programme launch` by hand before the claim moves to the session - counted under `orchestrator/starts.lock` with the ticket's own claim left out; with no place it starts nothing, exits 3 and says `host_full`, `load_high` or `starts_busy`. A bare `claim` starts nothing and is not gated"
    first: true
    reason: only the walk counted the host, so on 2026-12-25 five event runs relaunched five tickets beside the five the walk had just started, 10 sessions against a cap of 5
  - key: programme.refused-relaunch-is-queued
    choice: "an event run whose relaunch found no place answers `HELD wait: no host place`, and the next pass that reads it releases the ticket once, as `rearm --held` does: the walk then starts it at its usual tier, with no further model run, no backoff and no page"
    first: true
    reason: a refused relaunch that waited for the ordinary backoff would lose every free place to the walk's own tickets, spend a model run at 1, 2, 4, 8 and 24 hours, then page
---
# 0024 — every start path asks the host cap

## Context

ADR-0021 put one cap over the host and enforced it in `drive`'s walk. ADR-0022 capped the event model runs beside it. A judgement run is told to relaunch a held ticket that can continue, and `relaunch` read neither the live claims nor the load. When the stop was lifted on 2026-12-25 at 02:07Z the walk started five tickets and then, within three minutes, the five event runs of the same tick started five more. The launch records name the caller: each of the second five has an event run's session as its `driver`.

decided-by: agent (ADR-0080).

## Decision

1. **One question.** The walk, `relaunch` and a hand `launch` read the same claims, cap and load gate. `relaunch` keeps `starts.lock` until its claim is written; a hand `launch` already has a claim on disk, so it lets go once it has counted. Neither holds the lock over a start or a session.
2. **Other refusals first.** A pause, a map the tick drives, the kill switch and a map that refuses claims keep their own output and exit codes.
3. **The walk stays the queue.** A refused relaunch does not compete by retrying. Its ticket goes back to the walk, which orders the whole host.

## Consequences

- A hand `launch` or `relaunch` on a full or loaded host is refused, on a hand-driven map too. `RELAIS_DRIVE_SESSION_HEADROOM` raises the cap. With no slot manager the cap is 1.
- Two hand launches after the last place may both be refused, since each counts the other's claim. The refusal names `relais programme release`.
- A walk that meets the lock held by a `relaunch` starts nothing in that pass; the next one, a minute later, does.
- An event run that words its answer otherwise falls back to the ordinary `HELD wait` backoff.
- Rollback: revert the change. A release already written is one an older relais reads, and it ignores the mark on the event.
