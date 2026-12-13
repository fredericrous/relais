+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-13"
+++
# Measure the ticket wait under follow-ups demand

## Question

relais v0.105.0 (ADR-0017, #732) makes a standing map's driver leave slots
for ticket demand. Seven days after the release, did ticket drivers wait
less, and how much did follow-ups yield?

- The ticket drivers' wait: from the first `free: 0` they read to their
  first claim, as a median and p90 over the 7 days after the release.
- The baseline: the median wait over the 7 days before the release, from
  the launch records (`launches/<id>.json`) and claims.
- The hours follow-ups spent yielding: standing answers with `demand > 0`
  or `cushion > 0`, and the hours it sat at `free: 0` while no ticket was
  claimed.

## Revisit when

- the p90 wait is not below the baseline, or
- follow-ups sat at `free: 0` for more than half the hours while no ticket
  was claimed.

Either one reopens ADR-0017's formula (the cushion, or the 5-minute
freshness window paired with the 2-minute refresh).

## Look at

`docs/plans/2026-12-06-tickets-before-follow-ups.md` (Verification, and
the po notes carried into implementation); the want records under
`<state dir>/programme-wants/`; the drive's `waiting: … (leaving slots to
…)` lines.

## Answer looks like

Three numbers and a verdict: the median and p90 ticket wait before and
after v0.105.0, the hours follow-ups yielded (and those at `free: 0` with
no ticket claimed), and "keep ADR-0017" or the formula change to make.

## Resolution

gist: not measurable from retained data; ADR-0017 stays, and the wait needs a history record before the measure can run.

The three numbers cannot be computed. Read on 2026-12-13 (v0.105.0 shipped
2026-12-06):

- `<state>/programme-wants/` holds one record per map (`ready`, `refreshed`),
  overwritten in place: no history, and no `demand` or `cushion` field, so
  the hours of yielding are not recorded anywhere.
- The drive's `pass.log` lines are `launched`, `done` and `pass` counts only.
  No `waiting: … (leaving slots to …)` or `free: 0` line is written, and the
  oldest log starts 2026-12-10, after the release, so there is no baseline.
- `launches/<id>.json` are the sessions' own outputs, with no claim-time
  pair to give a wait; the files dated 2026-12-04..06 number 34.
- `claims/` holds only live claims.

Neither revisit trigger can be tested, so neither fired: ADR-0017's formula
is kept unchanged. This is an absence of evidence, not a confirmation.

Follow-up: record each pass's capacity answer (free, demand, cushion, whether
a ticket was claimed) as a line in `pass.log`, then rerun the measure over a
fresh 7 days against a baseline from the same record.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f70-ticket-demand-wait-measure.md
