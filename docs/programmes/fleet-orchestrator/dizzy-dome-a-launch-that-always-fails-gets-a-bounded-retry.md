+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a launch that always fails gets a bounded retry

## Question

murky-hearth (greenlift PR #1743) made a failed launch retry at every pass,
with no count and no 24-hour judgement run. A launch that always fails now
repeats its `failed <id>: ...` line on every pass, forever. Bound the retry:
after a fixed number of failed passes the ticket is held with a reason, and
the bound is one named constant. Ticket sessions and drive launches share the
same rule.

## Look at

- `holds-until:` in `drive/fleet.rs`, and the retry paths the murky-hearth
  Resolution names (`tick::start_never_ran`, the takeover-then-launch path).
- murky-hearth's Resolution, the "retry is not counted" bullet.

## Answer looks like

A test in which a launch that always fails is tried the bound's number of
passes, then held with a reason naming the failed launch, and a test that the
bound is one constant. Both fail without the change.

## Resolution

gist: a drive launch that fails counts as a hold, so one that always fails bounces after `HOLD_CAP` passes, with each `launch failed:` reason in its page.

- A failed drive launch (a non-zero exit, or a launch that reached its wall
  with its claim released) records a counted hold, `launch failed: <why>`, keyed
  by the pass so one pass counts once. Sessions and launches add to one count
  against `drive::HOLD_CAP` (3), the constant that already bounces a ticket
  whose sessions end held; rearming forgives it.
- Not counted: refusals (exit 3, 8), interruptions (6, 129, 130, 143, -1, or a
  signalled pass), a cluster launcher that could not be spawned, an unconfirmed
  launch.
- A host-wide fault that exits 1 can bounce several tickets, each needing a
  rearm; a salvage restart whose launch fails is judged instead of tried again.
  Both accepted in the plan.
- The `holds-until:` on `restarts_unstarted` in `drive/fleet.rs` is gone.
- Tests in `drive.rs`: `a_launch_that_always_fails_is_tried_hold_cap_times_then_bounced`,
  `the_launch_bound_is_the_hold_cap_and_a_pass_counts_once`,
  `a_timed_out_launch_that_released_its_claim_counts`,
  `a_refused_or_interrupted_launch_counts_nothing`. The first three fail with the
  count removed, the last with the exclusions removed.
