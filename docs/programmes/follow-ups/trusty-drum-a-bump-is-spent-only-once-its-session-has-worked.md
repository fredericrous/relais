+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# A bump is spent only once its session has worked

## Question

On 2026-12-26 starry-garden was bumped at 03:48Z. The tick launched it at
14:09:12Z (`ticket_bump_launched` in
`~/.local/state/relais/orchestrator/events.jsonl`), during the DNS outage,
and the session died at once on `ENOTFOUND`. The launch had spent the bump:
`relais programme bumps` no longer listed it, `frontier` showed it ready with
no `[bumped]` mark, and it waited as a plain factory ticket until it was
bumped again by hand at 19:37Z.

A bump is the person's or a driver's order that a ticket goes first. A launch
that never did any work should not use it up. Should the bump stay until the
session has worked (a first commit or a first relais run, a minimum time
alive, or a report), and come back when the launch ended without one?

## Look at

- Where `ticket_bump_launched` is written and the bump removed.
- `relais programme bumps` and the bump queue's storage.
- loyal-gem (#1519): with its gate a launch no longer starts into an outage,
  but a session can still die at once for other reasons (a refused auth, a
  crash at start).

## Answer looks like

A decision on when a bump is spent, and a test: a bumped ticket whose launch
ended with no work keeps its place in the bump queue and is started first at
the next pass; one whose session worked loses its bump as now.

## Resolution

gist: a bump is spent once a launch after it reports, lives 5 minutes or starts an actor

A queued bump stays after the launch. It is spent by a `DONE` or `HELD`
report, 5 minutes alive with an exit status, or a started cluster actor. A
launch that did none of these keeps the bump and the ticket starts again, at
most twice, before it is judged (ADR-0028, decided-by: agent (ADR-0080)).
Plan: `docs/plans/2026-12-30-bump-spent-once-worked.md`.
