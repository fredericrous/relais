+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the unread lists now escape `:` and `%`, so a path holding the separator reaches the pass's children

Reproduced: a drive pass whose hung checkouts resolve under `st:ore` did not
tell `capacity` about them, because `unread_env` left the paths out. On Unix
each path now goes over its raw bytes with `%` as `%25` and `:` as `%3A`, and
`handed_down` decodes it. Windows cannot have the case: `join_paths` quotes `;`
and refuses only `"`, which no file name there holds. A `claim` told the lists
names the checkout under `st:ore` and starts no read there
(`crates/greenlift/tests/programme_drive.rs`). Plan:
`docs/plans/2026-12-30-unread-lists-carry-colon-paths.md`.
