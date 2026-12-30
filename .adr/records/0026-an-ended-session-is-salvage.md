---
id: ADR-0026
status: accepted
decisions:
  - key: programme.ended-session-restart
    choice: "a ticket whose newest Mac session ended without `DONE` (a `HELD`, a crash, no report, a spent run budget) and left an unmerged `prog/` branch is ready again at the next pass, in the `salvage` tier, with no judgement run - once: its second counted hold is judged by a model run and its third bounces it. Judged at once, as before: a `HELD` that names the person, sudo, a secret, a physical step, a rework, a preview or a wait, a bare `HELD`, a size handoff, a cluster actor's end, and a ticket with no unmerged branch or that the map keeps back (a blocker, a wait, a `held:` line, an open `held_on`). `HELD budget` and connection errors keep their own path. Each pass decides again from the launch; nothing but the hold is stored"
    first: true
    reason: on 2026-12-27 a ticket held on a spent run budget, its work pushed, waited for a model run that only said it could go on, while the pass gave places to other tickets; one restart costs little against that wait, and the hold count keeps a ticket no session can settle from restarting for ever
---
# 0026 — an ended session's ticket starts again first

## Context

A `HELD` or a session that ended with no report made an event, and a model run then relaunched, closed or held the ticket. ADR-0024 sent a relaunch refused a place back to the walk. For a ticket that only ran out of time the run adds a delay and a cost, and decides nothing.

decided-by: agent (ADR-0080). Plan: `docs/plans/2026-12-30-ended-session-is-salvage.md`.

## Decision

1. **Once.** A ticket session costs far more than a judgement run, so only the first counted hold restarts without one. `rearm` forgives the holds, and the count restarts.
2. **Decided again each pass.** A stored release would outlive a merge or a blocker that came after it.
3. **The reason is read as text.** Each class of words that names the person is looked for on its own, so `budget_exhausted; needs sudo` is judged.
4. **Leftovers survive.** The judgement run sorted the held report's leftovers. The next session's brief names the earlier answer instead.

## Consequences

- `events.jsonl` gains `ticket_salvaged`, one line per restart. No page.
- A session a person ended by a signal starts again too. A `held:` line keeps its ticket stopped.
- The worktree budget still applies to a restarted ticket.
- Rollback: revert the change. The holds on record are read as before.
