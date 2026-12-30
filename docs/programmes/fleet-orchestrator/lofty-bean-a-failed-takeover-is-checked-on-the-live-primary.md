+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a failed takeover is checked on the live primary

## Question

murky-hearth (greenlift PR #1743) was tested on fake state only, and its
Resolution says nothing was run against a live shared primary. Confirm on the
deployed primary that a takeover whose launch fails is taken over again at the
next pass, or name why not.

## Look at

- murky-hearth's Resolution and its two tests:
  `a_parked_branch_whose_start_never_ran_is_started_again` and
  `a_parked_restart_whose_launch_fails_leaves_its_map_open`.
- `relais programme takeover` as run on the deployed primary in rural-nectar.

## Answer looks like

A Resolution that records, from the primary's rows and the launch record, one
failed takeover followed by the next pass: the ticket is taken over again or
the reason it is not is named. Never pass `--steal`. If the primary cannot be
reached, say so and hold; do not test on fake state.
