+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# a second signal during reap, reclaim or clone git can leave it running

## Question

From brisk-lens (greenlift PR #1850), read from the code and not reproduced:
the `git` calls outside the programme load run under the same cancel flag with
no `interrupt::reading()` guard (`reap`'s `run_process`, `reclaim`,
`repos/clone`), so a second Ctrl-C may end greenlift and leave that `git`
running. Reproduce it with a pseudo-terminal test for each, then guard the
calls the way brisk-lens guarded the load's.

## Look at

- greenlift `crates/greenlift-core/src/procs.rs`: `interrupt::reading()` and
  the second-signal path.
- `reap`'s `run_process`, `reclaim` and `repos/clone` in greenlift.
- greenlift `crates/greenlift/tests/programme_drive.rs`: the
  `a_second_ctrl_c_*` tests.

## Answer looks like

Pseudo-terminal tests in which a second Ctrl-C during each of these `git`
calls leaves no `git` running after greenlift exits, and the tests pass.

## Resolution

gist: `reclaim` and `repos clone` git calls now hold the second-signal guard, so a second Ctrl-C no longer leaves their `git` running; `reap` had no such call.

Reproduced with three pseudo-terminal tests in
`crates/greenlift/tests/programme_repos.rs`, one per call path: `reclaim --yes`
stuck in a probe (`status --porcelain`, the `RealProbes` runner), `reclaim
--yes` stuck in `rev-list --stdin` (`git_fed`) and `repos clone` stuck in the
clone (`quiet_git`). Without the guard a second Ctrl-C 2 ms after the first left
the stuck `git` running in 11, 14 and 15 of 20 runs; with it, 0 of 20 each.

The fix is `procs::run_interruptible`: `run_with_timeout` cancelled by the
deferred-signal flag under an `interrupt::reading()` guard, used by
`reap.rs`'s `run_process` for the `RealProbes` runner, by `quiet_git` and by
`git_fed`. The probe runner's other callers (`stranded`'s board read and
probes, the drive intake's `branch_tips`) are guarded too, and
`features/stop-a-running-command.md` says so. `programme reap` has no
unguarded flag-cancelled `git`: its `git` runs go through `Real`, which no
signal cancels, its fetch was already a guarded read and its map loads are
guarded. Its `programme launches` probe (a `greenlift` child, flag-cancelled
through `run_session_with_timeout`) has no guard yet; it is left for a
follow-up. Plan:
`docs/plans/2027-01-01-second-signal-guards-reap-reclaim-clone.md`.
