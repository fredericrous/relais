+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Install the relais watcher on this host

## Question

The f66 Resolution names the watcher as the step before its recount: no relais launchd job is loaded on this host, so t22's `watch --end-dead` has never run unattended here. Install it with `relais install --watcher --write` and record the install date. Only the install is this ticket; the recount waits on it in `mental-carpet`.

## Look at

- `relais install --watcher` preview first (no `--write`), and read what it would write.
- `~/Library/LaunchAgents/relais.programme-watch.plist` after the install: its write date is the install date.
- Source: f66 Resolution (`docs/programmes/follow-ups/f66-end-dead-retaken-claims.md`).

## Answer looks like

`relais doctor` and `launchctl list` show the relais watcher loaded, and the install date is recorded in the Resolution. If the install refuses (a `tick = "pane"` machine.toml setting, see f214), hold with the refusal line and no retry.
