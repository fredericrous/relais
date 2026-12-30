+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# unread checkout lists drop paths containing a colon

## Question

`unread_env` in `crates/greenlift/src/cli/programme/drive.rs` (around lines
419-430) leaves a checkout path containing `:` out of the unread lists the drive
passes to its `claim`, `launch` and `capacity` children. A child's refusal can
then name a different checkout than the `drive` line, or blame slow reads when a
checkout timed out. Reproduce it with a checkout path holding `:`, then carry
such paths (an encoding that survives the separator, or a file) with a test.

Found by the unix reviewer of exact-radish by reading the code; not reproduced.
This is urban-hound's code (greenlift PR #1662).

## Look at

- `crates/greenlift/src/cli/programme/drive.rs` (`unread_env`)
- where the children read that list back

## Answer looks like

A PR whose test drives a pass with an unread checkout whose path holds `:`, and
the child's message names that checkout; or a Resolution showing it cannot occur.

Filed by the fold of exact-radish (greenlift PR #1708) from its leftovers.
