+++
type = "task"
mode = "afk"
status = "open"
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
