---
id: ADR-0028
status: accepted
decisions:
  - key: programme.ended-session-restart
    choice: "a ticket whose newest Mac session ended without `DONE` (a `HELD`, a crash, no report, a spent run budget) and left an unmerged `prog/` branch is ready again at the next pass, in the `salvage` tier, with no judgement run - once: its second counted hold is judged by a model run and its third bounces it. A bumped ticket whose launch after the bump did no work (no report, and no exit status dated 5 minutes or more after the launch) and left no unmerged branch is ready again in the `bumped` tier, with no counted hold, at most twice per bump; the third is judged. Judged at once, as before: a `HELD` that names the person, sudo, a secret, a physical step, a rework, a preview or a wait, a bare `HELD`, a size handoff, a cluster actor's end, a ticket with no unmerged branch that is not such a bumped one, and a ticket the map keeps back (a blocker, a wait, a `held:` line, an open `held_on`). `HELD budget` and connection errors keep their own path. Each pass decides again from the launch; only the hold and a bump's idle sessions are stored"
    replaces: [ADR-0026]
    reason: on 2026-12-26 a bumped ticket's launch died at once on a network error and the bump, an order that the ticket goes first, was spent on a session that did nothing; two restarts cost little, and the limit keeps a session that dies every time from starting for ever
---
# 0028 — a bumped ticket's idle launch starts again

## Context

A bump left the queue when its ticket was launched. A session that died at once had used the order up.

decided-by: agent (ADR-0080). Plan: `docs/plans/2026-12-30-bump-spent-once-worked.md`.

## Decision

1. **Spent on work.** A report, 5 minutes alive with an exit status, or a started cluster actor.
2. **Twice.** Two idle launches restart; the third is judged as any ended launch, and the bump stays queued.
3. **ADR-0026 is otherwise unchanged.** An unmerged branch is salvaged as before.

## Consequences

- `events.jsonl` gains `ticket_bump_spent` and `ticket_bump_kept`.
- Rollback: revert the change. The queue entries are read as before; `programme-bumps/idle/` is ignored.
