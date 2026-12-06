---
id: ADR-0017
status: accepted
decisions:
  - key: programme.standing-yields-to-tickets
    choice: "`relais programme capacity` gives a standing map's driver `cap − in_flight − others − max(demand, cushion)`, at least 0, where `demand` is the sum of `ready` over the fresh want records of other maps and `cushion` is 1 when the cap is 2 or more and any fresh record exists (else 0); a ticket map (approved or legacy) is judged as before. A ticket map's driver records its unclaimed ready count with `--ready <n>` (`0` deletes the record) in `<state dir>/programme-wants/`, refreshes it every 2 minutes while unclaimed ready work remains, and clears it when the drive stops; a record not refreshed for 5 minutes, or one that does not parse and whose file is older than that, counts for nothing. Only runnable maps record demand; running sessions are never stopped"
    first: true
    reason: "the follow-ups map's driver took every host slot while approved programmes' drivers waited at `free: 0` (reported 2026-12-06: tickets are more important than follow-ups); the person chose demand-aware yielding over a fixed reserve, so follow-ups keep the whole host when no ticket driver is live"
---
# 0017 — a standing map leaves slots to ticket demand

## Context

Programme drivers share the host's slots first come, first served. The follow-ups map (`status = "standing"`) holds dozens of ready tickets, so its driver could fill every slot, and an approved programme's driver read `free: 0` for up to its 30-minute wait cap. The person said tickets are more important than follow-ups.

ADR-0095 in the decisions corpus (`work.programme-map`) says a driver "claims every ready, due ticket it can start now". This decision narrows "can start now" for a standing map: a slot a ticket map is waiting for is not one it can start into.

Two shapes were weighed on 2026-12-06. A fixed reserve (always leave N slots) idles follow-ups even when no ticket driver runs. Demand-aware yielding leaves exactly what live ticket drivers ask for, plus one cushion slot while one is live. The person chose the second.

## Decision

1. **Want records.** `relais programme capacity --ready <n>` on a runnable map writes `{slug, ready, refreshed}` atomically (a temporary file renamed into place) under `<state dir>/programme-wants/`, one file per map; `--ready 0` deletes it. A map that is not runnable deletes its record and warns. On a standing map the flag is ignored with a warning. A failed write warns and the answer still prints.
2. **The standing answer.** `free = cap − in_flight − others − max(demand, cushion)`. It is a max, not a sum, because demand already implies a live driver. At cap 1, and in the fallback with no host slots, only demand counts. `--json` gains `priority`, `demand`, `cushion` and `yielded_to`, always present.
3. **Freshness.** A record counts for 5 minutes after its `refreshed`. A record that does not parse, or one dated more than 60 s ahead, is judged by its file's modification time under the same window and counts as ready 1, with a warning naming the `rm` that removes it. A killed driver (SIGKILL included) stops counting within the window.
4. **The drive.** The programme skill's Drive step 2 passes `--ready` with the tickets it could start now and has not claimed, calls capacity again after its claims, repeats every 2 minutes while unclaimed ready work remains (past the 30-minute wait cap too), and runs `--ready 0` when the drive stops. An older relais rejects the flag with exit 2; the drive retries without it and says so once.

## Consequences

- Follow-ups idle while a ticket driver waits, and keep one slot free while a ticket driver is live with ready work (cap ≥ 2). That is the accepted cost.
- A slot a ticket driver has seen but not yet claimed stays reserved until its next refresh: over-reserving for one refresh is the safe side.
- Running follow-up sessions are never stopped: the first waiting ticket waits for the shortest-lived one to end.
- No ledger or schema change; the records live beside the claims in the state directory.
- Rollback: revert the change, and delete `<state dir>/programme-wants/`.
- ADR-0095's clause is amended through the decisions inbox, filed before this lands.
