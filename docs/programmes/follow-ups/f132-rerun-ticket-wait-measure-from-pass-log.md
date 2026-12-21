+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-21"
+++
# Rerun the ticket-wait measure from the pass.log capacity lines

## Question

f124 made `pass.log` record `capacity ready=R free=F demand=D cushion=C launched=L` per pass and launch records carry
`claimed_at`. Over the 7 days after the release carrying f124, compute the three f70 numbers (see
`f70-ticket-demand-wait-measure.md`): passes with `ready>0 free=0` (the wait, counted as the time from a ticket's first such pass to its `launched` line), spawn time (`launched_at - claimed_at`, near zero by design),
and the hours follow-ups yielded (`yielded=`). Take the baseline from the same record. Give a verdict on ADR-0017.
The agent judges, on request.

## Look at

- `<state dir>/orchestrator/` drive dirs' `pass.log`, `<state dir>/launches/*.launch.json`.
- `f70-ticket-demand-wait-measure.md` and f124's Resolution for the line format.

## Answer looks like

A Resolution with the three numbers, the baseline, and a verdict on ADR-0017.

## Resolution

gist: ticket wait median 1.05 h, p90 3.94 h over 6.9 days of capacity lines; no baseline exists, so ADR-0017 stays.

Read 2026-12-21 from every `<state>/drive/*/pass.log` (654 `capacity` lines, 2026-12-15T00:43Z to
2026-12-21, from v0.112.0, which carries f124: a 6.9-day window, not 7) and 377 `launches/*.launch.json`
with `claimed_at`.

- Wait (first pass with `ready>0 free=0` to the pass whose line has `launched>0`, per map): 90 waits,
  median 1.05 h, p90 3.94 h, max 49.8 h (3 over 22 h, all maps held by the disk-low floor or a pause).
  250 of the 654 passes (38%) had `ready>0 free=0`.
- Spawn time (`launched_at - claimed_at`): median 9 s, max 128 s over 377 launches: near zero, as designed.
- Yielding: 157 passes (24%) carry `yielded=`, standing maps leaving slots to ticket maps. The 38% at
  `free=0` is below the half the revisit trigger names.
- Baseline: none. The capacity lines start with v0.112.0, so no pass before it records a wait, and f70
  showed the launch records cannot give one. This window is the baseline for any later change to the
  formula; a run against it needs a second window.

Verdict: keep ADR-0017. The first revisit trigger (p90 not below baseline) cannot be tested; the second
(follow-ups at `free: 0` over half the hours with no ticket claimed) did not fire (38% of passes at
`free=0`, and those include passes while a ticket was claimed). Absence of a baseline, not confirmation.
The p90 of 3.9 h is the figure a later change to the cushion or the freshness window is compared with.

decided-by: agent (ADR-0080)
