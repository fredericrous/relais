+++
type = "task"
mode = "afk"
status = "open"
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
