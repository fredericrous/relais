+++
type = "task"
mode = "afk"
status = "open"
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
