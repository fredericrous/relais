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

## Handoff

2026-12-25, held. The code is on this branch in full (plan: `docs/plans/2026-12-25-killed-probe-leaves-no-git.md`); the ticket is still
open and no pull request exists. The plan's `## Implementation review` holds
the review's state.

- relais run `run-663737cb0f02a-14202` ended `blocked (baseline_unrunnable)`:
  `pre-commit-cargo-test` failed on the candidate, then the base revision hit
  the 1800 s wall limit twice, so there was no verdict to compare with. The
  committed code is that run's candidate 1, plus the rebase below.
- The candidate's one red test was
  `closing_the_terminal_ends_the_viewer_within_a_second`
  (`programme_graph_tty.rs`), a 1 s limit on code this change does not touch.
  Alone, with the candidate applied, it passed 3 times out of 3. The full
  suite has no green run on this change.
- Rebased by hand over t70, which lets a signal end a probe. That kill left
  the git running too, so `run_session_with_timeout` takes the cancel flag and
  kills the session on both ends. The plan speaks of the wall only.
- Observed on macOS: the `procs` tests (30) and the drive and reap tests (141) pass after the rebase,
  a git killed on a signal included.
  With `run_bounded` put back on `run_with_timeout`, the own-group and
  the orphan git tests fail
  ("git 20420 outlived its probe"). Linux and Windows: not run.
- Next: a green full suite, then the ticket's Resolution, the pull request with the `full-ci` label, and the
  merge once green.
