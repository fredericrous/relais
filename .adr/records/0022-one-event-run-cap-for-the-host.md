---
id: ADR-0022
status: accepted
decisions:
  - key: programme.host-event-run-cap
    choice: the drive's event model runs have one count for the host, beside the ticket sessions' - the live runs recorded in every programme's `events.json`, the root sessions' relay and wait runs included and any older than 6 hours left out - against the same number as the session cap (slot cap plus headroom, 1 with no slot manager); none starts while the load gate is shut; an `ended` or `held` event reserves its place before any map of the drive starts a run, and a map whose event found none starts no ticket
    first: true
    reason: the limits were per programme (3 judgement and 6 closure runs a pass), so on 2026-12-24 one tick started about 31 `claude -p` runs in 30 seconds and the 1-minute load passed 350; the demand is about 193 runs a day of 20 minutes, which 5 places serve twice over
  - key: programme.launch-load-gate
    choice: a launch is held back when the 1-minute load is at or over the slots' own limit while a slot is held, and at or over the limit of a full pool while none is; a fixed slot count and a load that cannot be read hold nothing back
    first: true
    reason: an empty pool never shuts for a slot waiter, so that one job always runs; a launch has no such need, and the gate read open at load 357 because no slot was held
---
# 0022 — one event-run cap for the host, and a launch gate of its own

## Context

ADR-0021 capped ticket sessions over the whole host and said nothing starts while load shuts the slots. Two ways past it stayed open. The model runs a drive starts for events (a closure to fold, a held ticket to judge) were limited per programme only. And the load reading was a slot waiter's, which is open whenever no slot is held.

decided-by: agent (ADR-0080).

## Decision

1. **A count of its own.** Event runs do not take ticket places: a run that finishes a ticket must not wait for another ticket's session to end. At the worst the host holds the session cap twice over.
2. **Reserved first.** Every map is prepared, and has reserved a place for each `ended` or `held` event it will run, before any map starts a run. A map with nothing to start therefore finishes after the walk too.
3. **Held back is not failed.** No attempt and no daily count is spent; the event is tried again by the next pass.
4. **The empty pool's limit** is what the load test allows with every slot held: 30 on 6 cores and 3 slots. The bare `cores` limit would hold launches on a host that is merely in use.

## Consequences

- A burst of closures is folded over several ticks. The maps' order is close to fixed, so in a long shortage the last maps wait longest.
- `watch`'s relay and wait runs are counted and not held back: they have their own host-wide limits, 3 a tick and 60 a day.
- Two drives at once can start more than the cap between the other's count and its spawns.
- Rollback: revert the change; no state is written.
