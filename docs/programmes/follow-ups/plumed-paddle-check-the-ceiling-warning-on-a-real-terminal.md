+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Check the ceiling warning on a real terminal

## Question

The ceiling mismatch warning now prints as four lines of at most 80 columns
(cosmic-spring, PR #1526). Its test checks the widths, but nobody has looked
at it on a real terminal, because that needs two nodes sharing a primary.
Check the rendered warning once on a real terminal, or in a pseudo-terminal
run that a machine can drive, and record what was seen.

Filed from the leftovers of cosmic-spring (PR #1526, merged as d16e0c36), by
the fold of its answer.

## Look at

- `crates/greenlift/src/shared_state/switch.rs` and the warning printed from
  `crates/greenlift/src/cli/orchestrator.rs`.

## Answer looks like

The warning's four lines are seen in a terminal (or a pty capture) with the
figures set to the widest case, each line at most 80 columns, and the capture
is named in the ticket's Resolution. If two nodes cannot be set up, the ticket
says so and names what would be needed.
