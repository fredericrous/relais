+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: yes; a probe that a drive pass or a reap ends at its wall, or on a signal, now takes its `git` processes with it: relais runs it in a session of its own and kills every process of that session.

- Mechanism: a shared session, killed by scan, neither of the two the ticket names. `run_session_with_timeout` (`crates/greenlift-core/src/procs.rs`) starts the probe with `setsid`. At the wall or on a cancel it kills the probe's group, then ends every other process whose `getsid` is the probe's pid, each `git` with its own group among them: SIGTERM first, so a git removes its lock files, and SIGKILL 500 ms later. It scans again until none is left, for at most 2 s. The probe is reaped only after that, so its pid cannot be recycled meanwhile.
- Why not a shared process group: the 30 s supervisor inside the probe kills one hung git by its group, and could no longer do so without killing the probe. Why not a reap by parent pid: it misses a git whose own parent already died.
- What survives: a ticket session that a `launch` started has a session of its own, so it is not touched.
- When something is left after 2 s, or the processes cannot be listed, the timeout error says so with the pids.
- Pinned by `a_bounded_run_ends_the_git_a_probe_put_in_its_own_group` (`crates/relais/src/cli/programme/drive.rs`): a probe starts a real git that sleeps in its own group, the wall is reached, and neither that pid nor its group is alive. It fails on the code before the change ("git 20420 outlived its probe"). Beside it: an orphaned git, a git ended on a signal, a child in its own session that must survive, and a process that cleans up on SIGTERM.
- Windows is unchanged (`taskkill /T` already walks the tree). On a Unix other than Linux and macOS there is no process list to read, and the group alone is killed, as before.
