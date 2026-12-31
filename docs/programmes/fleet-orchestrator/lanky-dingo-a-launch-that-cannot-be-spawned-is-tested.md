+++
type = "task"
mode = "afk"
status = "open"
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

## Handoff

2026-12-31 held. Both tests are written and committed on this branch; the
ticket stays open. relais run `run-663ec85fe3296-3b50` ended
`budget_exhausted`: the full suite queued for a host slot past the wall
budget. Its one gate failure before that was the known flaky
`closing_the_terminal_ends_the_viewer_within_a_second` (dainty-foal).
Run by hand after it: both new tests pass, and each of the two mutations
fails its own test. Implementation and Rust review ran; the branch is pushed.
Next: a green full gate run, the Resolution with `status = "closed"`, PR, merge.
