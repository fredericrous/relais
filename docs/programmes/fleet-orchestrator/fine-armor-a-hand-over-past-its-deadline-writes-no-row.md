+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A hand-over past its deadline writes no row

## Question

A hand-over that hits its deadline can still write the claim row afterwards,
which leaves the ticket tied to a session that never ran, with no warning and
no test. Make a hand-over past its deadline write nothing (or undo its write)
and say so. Needed before any node goes `shared_state = "external"`.

Filed by the fold of homey-quill (PR #1491), from its leftovers (second implementation-review round).

## Look at

- `crates/greenlift/src/cli/programme/hold.rs`: `hand_over_shared`.

## Answer looks like

A test where the hand-over's deadline passes before the row write: no row
names the unstarted session, and the pass prints a warning.
