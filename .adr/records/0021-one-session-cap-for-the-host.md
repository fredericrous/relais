---
id: ADR-0021
status: accepted
decisions:
  - key: programme.host-session-cap
    choice: one count covers the host - the live `work` claims of every programme on the node, those of ended sessions left out - against the slot cap plus a headroom (`RELAIS_DRIVE_SESSION_HEADROOM`, else machine.toml `[drive] session_headroom`, else 2); with no slot manager the cap is 1 with no headroom; nothing starts while load shuts the host slots; a slot held by a session with no claim is reported and not subtracted
    first: true
    reason: each map was given the whole host, so about 7 active maps came to 15 to 26 sessions and a load of 178 on 2026-12-24, which shut the slots every session waits on; the person chose one cap of slots + 2 for the host
  - key: programme.start-order
    choice: "`drive --all` puts the ready tickets of every map it prepared in one list and gives each free place to the first - a ticket resumed from its branch, then a bumped one (oldest bump first), then the factory lane and the repair of a red main, then an approved map's ticket (or a standing map's due one), then a standing map's; within a tier dated ones first, then the one ready longest. `lane = \"factory\" | \"normal\"` is set on a map and on a ticket, and the ticket's wins"
    first: true
    reason: a bump ordered tickets only inside its own map's free slots, so three factory tickets bumped on 2026-12-24 waited over an hour while standing maps started 8; the person asked for the tickets that make the factory faster to start first
  - key: programme.standing-yields-to-tickets
    choice: "`relais programme capacity` gives a standing map `host places free − max(demand, cushion)`, at least 0, where `demand` is the sum of `ready` over the fresh want records of other maps and `cushion` is 1 when the slot cap is 2 or more and any fresh record exists (else 0); in a drive's walk only the records of maps the drive did not prepare count, and only against a standing map's tickets that are neither resumed, bumped nor in the factory lane. An approved map's ready count is recorded with `--ready <n>` (`0` deletes it) in `<state dir>/programme-wants/`; a record not refreshed for 5 minutes, or one that does not parse and whose file is older than that, counts for nothing. Running sessions are never stopped"
    replaces: [ADR-0017]
    reason: the walk starts the approved maps' own tickets before any standing one, so taking their demand off the free places too would count them twice; demand from a hand drive or a busy map still has to be left room
---
# 0021 — one session cap for the host, a factory lane first

## Context

ADR-0017 judged each map against the whole host: `free = cap − own tickets in flight − slots others hold − yield`. A session that thinks or waits in line holds no slot, so a map never saw the other maps' sessions. The tick drives every map, and on 2026-12-24 that came to 15 live claims at 04:58 and 21 at 06:25, with the 1-minute load at 178. The load came from the sessions and their language servers, and it shut two of the three host slots (`load 19 >= 14`), so 17 jobs waited while one ran.

The same rule starved a bump: it went first among its own map's free slots, and a map with two sessions had none.

The person decided on 2026-12-24: one cap for the whole host, `slot cap + 2` to begin with and to be tuned from `waits.jsonl`; a factory lane set on a map and on a ticket, the ticket winning; running sessions drain on their own; and a pass that starts nothing while load shuts the slots.

## Decision

1. **Count.** `Store::live_work_claims` reads the claims of every programme of the node. A claim on a closed ticket counts, since its session still runs. A directory that cannot be read is an error, never 0.
2. **Load.** Capacity reads the same admission `relais slots` prints. Shut gives no free place. A load that cannot be read shuts nothing, and ends no episode. `events.jsonl` gets one `load_shut` per episode and one `load_open` at its end.
3. **Order.** Every map is prepared first and keeps its lock when it has tickets to start. `starts.lock` keeps two drives from reading the same free place; it is never waited for. The claim, the launch and the release of a ticket each end at 5 minutes, since the lock is held over them. Only a launch that happened takes a place, or one that reached that wall after its claim moved to the session: that session may run, so the claim is kept. A claim still the pass's own is released. A map whose launch failed starts no more in that walk; the others go on.
4. **Yield.** As the head above states it.

## Consequences

- `free` in `programme capacity --json` counts session places, not slots: a breaking change for a caller that read it as slots.
- A machine whose sessions are light can raise `session_headroom`. The `+ 2` is a starting value.
- relais 0.119.0 and older read a map with a `lane` key as invalid, and report the key on a ticket: install before driving a tagged map.
- The fleet record behind `work.programme-map` (decisions ADR-0105) says a driver has one capacity figure with no cap beside it, orders maps its own way, and gives a standing map its own room. This record narrows those three clauses for relais's tick; the amendment is filed there.
- Rollback: revert the change. The lock, the markers and `ready-since.json` in the state directory are then ignored.
