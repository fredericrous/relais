+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# An idle quiet watcher costs far less

## Question

`relais quiet watch --protocol` runs once per Claude Code session with the
plugin. On 2026-12-23 there were 25 of them, 17 under headless `claude -p`
ticket and tick sessions, which have no screen to draw the pane on. Each polls
every 250 ms, lists the active-run directory and reads and parses every entry
(17 at the time), so 25 watchers make about 100 polls a second. `ps` showed
about 2.5% of a core each on a loaded host (64% together); one watcher's
lifetime average was 4:36 of CPU in 6 h 32, about 1.2%.

Which of these cut that cost without changing what an interactive pane shows?

1. A headless session starts no watcher, if nothing there reads its events.
2. The poll is slower when no run of interest is writing.
3. An entry whose size and modification time did not change is not parsed again.

## Look at

- `crates/relais/src/quiet.rs`: `POLL`, `poll`, `watch`, `entry_files`.
- `claude-plugin/hooks/register.ts`, where `ensureWatcher` is called at session start.
- `claude-plugin/hooks/quiet-watch.ts` and `quiet.ts`, for who reads the events.
- `docs/quiet-runs.md`.
- Before-count: 2.5% of a core per watcher, 25 watchers (2026-12-23).

## Answer looks like

The options that are safe are built, with a test for each. The CPU time of one
idle watcher over 60 s, with the same entries in the directory, is recorded
before and after. An interactive session still shows a new run within 2 s.
