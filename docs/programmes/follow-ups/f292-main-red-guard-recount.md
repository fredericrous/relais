+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2027-01-02"
+++
# Recount the main-red guard when its 14-day window completes

## Question

From blue-factory t23 (closed 2026-12-21, PR #124). The main-red guard
(`docs/plans/2026-12-18-main-red-guard.md`) carries a Target in its plan with
a baseline: 9 of 35 launches were HELD on a red main. Its window opened
2026-12-19 and runs 14 days, so it completes on 2027-01-02.

When the window completes, count the launches HELD on a red main over the same
window length and compare with the baseline rate. Read-only; a rise starts a
sample read, not a revert.

## Answer looks like

The count, the baseline, the rate and the sample-read outcome if the count
rose.

## Resolution

Not started. Due 2027-01-02.

## Handoff

held: waits on blue-factory t98 (does the harness-change cause measure belong to G2)
