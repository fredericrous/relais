+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a launch that cannot be spawned is tested

## Question

dizzy-dome (greenlift PR #1781) counts a failed drive launch as a hold, but no
test covers a launch that cannot be spawned at all. Add tests in `drive.rs`:
a launch whose spawn fails with `NotFound` bounces the ticket after
`drive::HOLD_CAP` launches, and one whose spawn fails with `Interrupted`
records no hold. This was the backend code reviewer's final low finding on
PR #1781, left unfixed because changing the tree would have restarted every
review.

## Look at

- dizzy-dome's Resolution, and its four tests in `drive.rs`
  (`a_launch_that_always_fails_is_tried_hold_cap_times_then_bounced` and
  `a_refused_or_interrupted_launch_counts_nothing` are the closest).
- The `FailsToLaunch` test fake.

## Answer looks like

Two tests, each failing when the spawn-error arm of the count (or of its
interrupt exclusion) is removed.

## Resolution

gist: tests hold both sides of the spawn-error arm of a drive launch's count

Two tests in `crates/greenlift/src/cli/programme/drive.rs`, with a
`LaunchFault::CannotSpawn(kind)` fault on the `FailsToLaunch` fake:
`a_launch_that_cannot_be_spawned_is_bounced_after_hold_cap` (`NotFound`) and
`a_launch_whose_spawn_is_interrupted_records_no_hold` (`Interrupted`). Making
the `Err` arm of `counts_as_failed` answer `false` fails the first; making it
answer `true` fails the second. No product code changed. Plan:
`docs/plans/2026-12-31-unspawnable-launch-tested.md`.
