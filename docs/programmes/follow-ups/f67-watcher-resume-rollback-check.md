+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: keep the watcher on: 0 `resumed`, 0 `gave up`, 0 `failed` in the five days since the plist was last written (2026-12-06), so no driver was resumed wrongly.

Read on 2026-12-11:

- The plist `~/Library/LaunchAgents/relais.programme-watch.plist` was last written 2026-12-06 (not 2026-12-04; `actions.log` is append-only, so, if a watcher ran then, its absence covers 2026-12-04 to 2026-12-06 too) and runs `watch --all --end-dead --resume` every 60 s. `<state>/watch/last-tick` is from 2026-12-11 00:15 (read on 2026-12-11), so the watcher was running then; the log's absence assumes it ran through the window, which one timestamp does not prove.
- `<state>/watch/actions.log` does not exist. Every action except `waiting`, `busy` and `paused` (stderr only) appends a line to it, and with `--end-dead` any dead claim holder would at least log `freed`, so no action was taken: `resumed` 0, `gave up` 0, `failed` 0, `skipped` 0. No `no-resume/` marker exists either.
- With no `resumed` line there was no resumed driver to read `alive` on the next tick: 0 of 0.
- `launchd.err` holds only launch-record parse warnings (`missing field version`) and budget lines, none about `watch`.

Verdict: the rule rolls back on any `gave up` or any resumed driver not `alive`; both are 0, so keep it on. The window was only vacuously clean: the watcher never met a dead driver, so `--resume` itself is untested live. Re-judge once an `actions.log` line exists.
