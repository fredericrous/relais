+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# a second signal during reap's launches probe can leave it running

## Question

From ample-magnet (greenlift PR #1879), read from the code and not
reproduced: `programme reap`'s `programme launches` probe is a `greenlift`
child cancelled by the deferred-signal flag through
`run_session_with_timeout`, with no `interrupt::reading()` guard, so a second
Ctrl-C may end greenlift and leave that probe (and its `git`) running.
Reproduce it with a pseudo-terminal test, then guard it the way ample-magnet
guarded `reclaim` and `repos clone` (`procs::run_interruptible`, or the same
guard around the session runner).

## Look at

- greenlift `crates/greenlift-core/src/procs.rs`: `run_interruptible`,
  `run_session_with_timeout`, `interrupt::reading()`.
- greenlift `reap.rs`: the `programme launches` probe.
- greenlift `crates/greenlift/tests/programme_repos.rs`: ample-magnet's three
  second-signal pseudo-terminal tests.
- greenlift `features/stop-a-running-command.md`.

## Answer looks like

A pseudo-terminal test in which a second Ctrl-C during reap's launches probe
leaves no probe process running after greenlift exits, the test passing, and
the feature file naming the probe as guarded.

## Resolution

gist: a second signal during reap's launches probe no longer leaves the probe's `git` running

Reproduced on a pseudo-terminal: greenlift died inside the 500 ms grace of the
probe's session kill and left its `git` running. `running` in
`cli/programme/reap.rs` now holds `interrupt::reading()` over the probe, so the
drive tick's reap is covered too. The new test in `programme_repos.rs` passed
20 of 20 with the guard and failed 20 of 20 without it (macOS).
`features/stop-a-running-command.md` names the probe. The drive's own probes
(`run_bounded`) have the same gap and are not changed here.

