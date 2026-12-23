+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2026-12-16"
+++
# Measure programme capacity answers of free 0 with no live session

## Question

Measure `relais programme capacity` over the first 5 drives: count the answers of `free 0` given while no ticket session was alive (dead claims). Hold or roll back if any drive stalls more than 30 min or more than 10% of answers are such zeros, until t21 wires watch (drive-only t24; filed 2026-12-02).

## Look at

- `docs/programmes/drive-only/t24-programme-capacity-command.md` (the dead-claim note)
- `relais programme capacity` output in the drive pass logs, and `relais programme watch --end-dead`

## Answer looks like

A count of capacity answers by drive, the number that were `free 0` with no live session, the longest stall, and a verdict: keep, or hold or roll back.

## Done when

- The measure is recorded in the ticket's Resolution with the counts.
- If a threshold was crossed, a ticket for the hold or rollback is filed.
