+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A killed read probe leaves no git child running

## Question

Filed from [t51](t51-frontier-no-fetch-hangs-agents-many-nodes.md)'s Resolution. `run_bounded` kills a probe's process group at `PROBE_WALL` (300 s). The git processes that probe started run in their own process groups, so the kill does not reach them, and they lose their 30 s supervisor with the probe. A killed probe can therefore leave git children running on the host. Should the probe's git children be reaped with it, so a timed-out probe leaves no process behind?

## Look at

- `crates/relais/src/cli/programme/drive.rs`: `run_bounded` and the kill of the probe's group.
- The git spawn sites under `crates/relais/src/programme/` that create their own process group (the 30 s supervisor).
- `ps -o pid,pgid,etime,command -g <pgid>` on a host where a probe was killed, as the check to repeat after the change.

## Answer looks like

A merged change, with a test, after which a probe killed at its wall leaves no `git` process from its run: the test starts a probe whose git child sleeps, kills the probe at its wall, and asserts that no process with that child's pid is alive. The Resolution states the mechanism chosen (a shared process group, or a reap by pid) and the test that pins it.
