+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# find what drives the relais tick on this Mac with no launchd job

## Question

Filed from the leftovers of [dapper-pillar](dapper-pillar-a-signalled-live-tick-stops-between-root-resumes.md)'s session (greenlift PR #1663, merged). On 2026-12-30 no relais launchd job was loaded on this Mac: `~/Library/LaunchAgents` held none, `launchctl list` named none, `~/.local/state/relais/watch/last-tick` was empty and `actions.log` ended on 2026-12-28T22:59:21Z. The map's Notes say a launchd job (`relais install --watcher --write`) runs the watch every 60 s.

Find out what drives the tick on this Mac now (the orchestrator, another job, nothing), then either reinstall the job or correct the Notes to say what runs.

## Look at

- `launchctl list`, `~/Library/LaunchAgents`, `relais orchestrator status`, and the processes running `relais programme tick` or `watch`.
- `~/.local/state/relais/watch/` and `~/.local/state/greenlift/` (see fluent-ferry's Resolution on the two state directories).
- The map's Notes, the "What exists" bullet.

## Answer looks like

What drives the tick on this Mac, with the evidence; and either the job reinstalled with a fresh `last-tick`, or the Notes corrected in the same PR.

## Resolution

gist: a herdr-pane `relais-tick-loop` drives the laptop tick every 60 s, not launchd; the Notes now say so

Evidence, 2026-12-30 10:46 CET:

- `ps`: pids 38389/38390, `python3 -I ~/.local/bin/relais-tick-loop`, started
  2026-12-23 22:56 under a fish shell (a herdr pane). The script supervises a
  setsid'd loop that runs `relais programme tick --quiet` every 60 s, after a
  headless `claude -p` canary through the LAN proxy.
- No relais job in `launchctl list` or `~/Library/LaunchAgents`: removed on
  purpose (the script's docstring: macOS Local Network privacy made every
  session a launchd tick started fail with ECONNREFUSED, 2026-12-11).
- The tick is alive: `~/.local/state/relais/watch/last-tick` had mtime
  10:45:42, and `relais doctor` prints `tick ran lately`. The file is empty by
  design: its mtime is the heartbeat (`heartbeat.rs`). `orchestrator/events.jsonl`
  and `resume.log` were written the same minute.
- `actions.log` ending on 2026-12-28T22:59:21Z means no resume or free since,
  not a dead tick: only those actions append to it (`watch/resume.rs`).
- `~/.local/state/greenlift/` is a stale copy (last written 2026-12-30 06:32);
  the live state is `~/.local/state/relais/`.
- `relais install --watcher` (dry run) would write
  `relais.programme-watch.plist`: this machine does not set `tick = "pane"`,
  so nothing stops a reinstall of the broken launchd tick beside the pane loop.

Not reinstalled: a launchd tick cannot reach the proxy. The map's Notes,
"What exists", are corrected in this PR.
