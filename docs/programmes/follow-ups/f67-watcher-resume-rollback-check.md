+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2026-12-11"
+++
# Judge the watcher's `--resume` after a week

## Question

The launchd watcher (drive-only t22) resumes a dead driver with `claude -p --resume`. After a week, did it resume any driver that was alive, or give up on one? Keep it on, or roll it back (`relais uninstall --watcher --write`)?

## Look at

- `<state dir>/watch/actions.log`: `resumed`, `gave up`, `skipped` and `failed` lines since 2026-12-04.
- For each `resumed` line, whether the next `watch` read that session `alive`.

## Answer looks like

Counts of `resumed`, `gave up` and `failed`, how many resumed drivers were `alive` on the next tick, and the verdict: roll back on any `gave up` above 0 or any resumed driver not `alive`.
