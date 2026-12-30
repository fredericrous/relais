+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a takeover whose launch fails is retried at the next pass

## Question

From rural-nectar (greenlift PR #1685), filed by its fold.
When the takeover claim succeeds but the launch then fails, a ticket with a
pushed branch falls back to the 24-hour judgement rule instead of being taken
over again at the next pass.

## Look at

- rural-nectar's Resolution; `drive/fleet/tests.rs`
  `a_lapsed_ticket_with_a_pushed_branch_is_taken_over`.
- The launch-failure path after a granted takeover.

## Answer looks like

After a failed launch the next pass takes the ticket over again (or names why
not), with a test that fails without the change.

## Resolution

gist: a parked branch whose row records a start that never ran is started again at the next pass, not after 24 hours, and a retry that fails leaves the map's other tickets to start.

- A takeover clears the old session before it launches, and a failed launch
  leaves the row `running` with no session and no live hold. The drive now reads
  that row as a start that never ran (`tick::start_never_ran`) and resumes the
  `prog/` branch, whichever node the row names. A merged, later, blocked,
  waiting or held ticket is left as before.
- The retry is not counted: one a pass, as for a ticket with no branch. A
  launch that always fails repeats its `failed <id>: ...` line and no longer
  reaches the 24-hour judgement run (`holds-until:` in `drive/fleet.rs`).
- A cluster spawn that fails is retried only by the Mac before the next UTC day.
- Tests: `a_parked_branch_whose_start_never_ran_is_started_again` and
  `a_parked_restart_whose_launch_fails_leaves_its_map_open`. Nothing was run
  against a live primary.
