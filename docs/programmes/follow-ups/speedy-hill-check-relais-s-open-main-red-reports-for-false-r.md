+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Check relais's main-red reports for false reds

## Question

The f292 recount found the rollback condition already met on `garage-operator`
(two false reds in 14 days, with six green/red flips), with at least one false
red traced to a stale cached file. The guard was kept on. It did not check the
reds on relais for false ones.

Read every relais `main_red` event in the window from 2026-12-19 up to, not
including, 2027-01-02 00:00 UTC, open or closed, and the matching `main_green`
lines, and each red job it names. Decide whether each red is real or false. The
plan (`docs/plans/2026-12-18-main-red-guard.md`) defines a false red as a red
followed by a green with no repair merged. A red with no green yet is recorded
as `open`, not counted as real or false. Record the count of real, false and
open reds, and for each false one, name the cause.

This measures the main-red guard's false-red rate on relais. It feeds the
rollback condition of `docs/plans/2026-12-18-main-red-guard.md`.

Source: the fold of f292 (`docs/programmes/follow-ups/f292-main-red-guard-recount.md`).

## Look at

- `<state>/orchestrator/events.jsonl`: the `main_red`, `main_green` and `main_red_stuck` lines for relais since 2026-12-19.
- The relais CI runs named in those lines, through `gh run view`.
- `docs/plans/2026-12-18-main-red-guard.md`: the rollback condition.

## Answer looks like

- A table: each relais red, its run, its job, and real, false or open, with the cause for each false one.
- A count of real, false and open reds over the window from 2026-12-19 up to, not including, 2027-01-02 00:00 UTC, set against the rollback condition.
