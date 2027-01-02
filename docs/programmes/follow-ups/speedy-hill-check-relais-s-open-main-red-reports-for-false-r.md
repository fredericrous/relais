+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Check relais's open main-red reports for false reds

## Question

The f292 recount read the main-red guard's reds on `garage-operator` and found
one false red, but did not check the reds on relais for false ones. Read each
open `main_red` report on relais and each red job it names, and decide whether
the red is real (a failing job on the default branch, not a stale cached result
or a re-run that passed). Record the count of real and false reds, and for each
false one, name the cause.

This measures the main-red guard's false-red rate on relais. It feeds the
rollback condition of `docs/plans/2026-12-18-main-red-guard.md`.

Source: the fold of f292 (`docs/programmes/follow-ups/f292-main-red-guard-recount.md`).

## Look at

- `<state>/orchestrator/events.jsonl`: the `main_red` and `main_red_stuck` lines for relais since 2026-12-19.
- The relais CI runs named in those lines, through `gh run view`.
- `docs/plans/2026-12-18-main-red-guard.md`: the rollback condition.

## Answer looks like

- A table: each relais red, its run, its job, and real or false, with the cause for each false one.
- A count of real and false reds over the window 2026-12-19 to 2027-01-02, set against the rollback condition.
