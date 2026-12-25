+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# A driver clear test times out waiting for t2 to start

## Question

`a_driver_clears_with_three_running_and_the_next_one_adopts_them` can time out at `waiting for t2 to start` (`crates/relais/tests/programme_clear.rs:194`), which fails a whole relais verification. Seen in stormy-stork's session (2026-12-25). f71 fixed another race in the same test (exit status); this is a start wait, not the exit status.

## Look at

- `crates/relais/tests/programme_clear.rs:194`, the wait.
- f71-clear-test-exit-status-race.md, for what was already fixed and its 200-run count.
- What starts t2 in the test and what the wait reads, under load.

## Answer looks like

- The cause, shown by a run that fails every time under a forced ordering or load, or a written account of what was tried.
- A fix that removes the race; a longer timeout alone is not enough.
- 200 runs in a row pass under load, with no slower a test.

## Resolution

gist: `programme launch` refused at once when another launch held the repository's lock; it now waits up to 60 s, and the test shows a launcher that ends early.

`t2` was not slow, it was refused. `launch` took `orchestrator/repo-<key>.lock`
with one try (since t71, `157863c657`). While `t1`'s launch held it, `t2`'s
printed `t2 not launched: alpha is in use by a removal or another start; try
again shortly` and exited 1. The test read no launcher's output, so it waited 60 s
for a session that nothing would start. The failing run kept no launcher output;
the refusal is the cause reproduced, on the same code path and symptom.

Evidence:
- Forced: with the lock held by another process, `launch t2` was refused 3
  times out of 3 and `t2` never started.
- Not forced: 31 of 180 launches refused, 8 worlds at a time. With the fix: 0.
- The clear test passed 222 times out of 222 beside a CPU load, and is no slower
  beyond noise (9.7 s before, 10.1 s after, means of 8 interleaved runs).

The fix, in `cli/programme/repos.rs` and `launch.rs`: a hand launch waits for the
lock, says so once, ends on a signal, and reads the pause, the ticket and the
kill switch again after the wait. The drive still tries once and skips.
`wait_for_starts` in the test fails at once, with the exit status and stderr,
when a launcher ends before its session starts, and waits for the recorded pid.

A second bound remains: the claim lock's 2 s (`LOCK_WAIT`). With 24 worlds at a
time, 16 of 180 launches ended on it, with its own message and retry command.

Plan: `docs/plans/2026-12-25-launch-waits-for-repository.md`.

## Handoff

2026-12-25, judgement run of the tick: the hand-applied candidate is accepted
(decided-by: agent, ADR-0080). It was reviewed twice, and all nine checks of
#1412 passed on three heads with these same patches, the last `210afafcb7`.
What is left is the merge:

- #1416 (t58, launches into a cluster actor) landed first and conflicts in
  `crates/relais/src/cli/programme/launch.rs`,
  `crates/relais/tests/programme_launch.rs` and
  `features/work-programme-tickets.md`. Rebase onto `origin/main`, keep both
  behaviours, and check what the repository wait and the re-reads mean for a
  launch into a cluster actor. Then run the launch, relaunch, repos and clear
  tests, and the reviews on the delta, since the patch changes.
- `a_full_laptop_leaves_the_cluster_seats_free` failed twice in CI on macOS
  here (jobs 160268923833 and 160309232909). It is lyric-shore's flake, seen
  on `main` too (job 160264381468), not this branch's: rerun the job.
- The leftovers of the first session are filed; do not list them again.
- Remove this section when the pull request merges.
