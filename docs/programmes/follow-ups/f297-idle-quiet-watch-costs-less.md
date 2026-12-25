+++
type = "task"
mode = "afk"
status = "closed"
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

## Evidence, 2026-12-24

Count checked with `ps -Ao etime,ppid,args | grep 'quiet watch'` at about 19:35 CET: 32 `relais quiet watch --protocol` processes. Their 31 distinct parent pids were all live `claude` processes: 24 headless `claude -p` runs (18 tick model runs for follow-ups, agents-many-nodes, relais-modularise and fleet-orchestrator, 6 ticket agents) and 4 interactive sessions. None was orphaned (no parent pid 1). Most were 6 to 10 minutes old. Only 2 were 1 day 2 h old, and their parents were two interactive `claude --resume` sessions of the same age. So no watcher outlived its session in this sample; the count follows the session count, and 24 of 32 sit under headless runs. This adds weight to option 1: the burst of 25 event runs after the 18:16 UTC stop lift (see `alpine-bakery-event-model-runs-count-against-the-host-session.md`) started as many watchers. The report of 35 watchers all 1 day 2 h old was not reproduced; if it recurs, record the parent pids of the old ones, since `quiet.rs` exits when the parent changes or a stdout write fails.

## Resolution

gist: all three cuts are safe and built: no watcher in a headless session until a surface attaches, a 1 s pace after 2 s without events, and no reparse of an unchanged entry; an idle watcher's CPU fell to a quarter.

1. **A headless session starts no watcher** (built). Every reader of the
   watcher's events draws: the pane, the status line, the toast. The plugin
   starts the watcher at `session.start` only when its input names a
   `surface` (null under `claude -p` and the SDK), and on the first
   `session.attach` otherwise. An engine that omits the field starts it as
   before. Live on Claude Code 2.1.358: `claude -p` with the branch plugin
   had 0 `relais quiet watch` children (the installed plugin, as control,
   had 1); an interactive session in tmux had 1.
2. **A slower poll when nothing happens** (built). The watcher cannot tell
   which session's runs matter, so "nothing happens" means no event: after
   8 polls in a row with none it polls every 1 s. It keeps 250 ms while a
   run's pid is dead with no `ended`, so that run still ends within 2 s
   (measured 1.74 s, 1.05 s before). A new entry on an idle watcher was
   announced after 0.8 s (0.37 s before), inside the 2 s bound.
3. **No reparse of an unchanged entry** (built). Each entry's parse is kept
   with its length, modification time and inode, stamped before the read;
   only a successful parse is kept.

CPU of one idle watcher over 60 s, its own `QUIET_ACTIVE_DIR` with 17 live
entries and static logs, run one after the other on the same host:
0.56 s before (origin/main 332592ad01), 0.14 s after (25%).

Plan: `docs/plans/2026-12-24-idle-quiet-watch-costs-less.md`.
