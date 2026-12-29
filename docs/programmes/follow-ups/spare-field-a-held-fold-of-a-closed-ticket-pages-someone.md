+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a held fold of a closed ticket pages someone

## Question

A fold run of a ticket that is already closed, which answers `HELD person`, or
`HELD wait` after its last rerun, pages nobody (`drive/runs.rs`, `settle`). The
closure then sits unfolded with no one told. This is older than
thin-pier's change.

What should `settle` do with such an answer: page the person as it does for an
open ticket's hold, or mark the event for the next tick?

## Look at

- `crates/greenlift/src/cli/programme/drive/runs.rs`, `settle`.
- `crates/greenlift/src/cli/programme/drive/events.rs`, where a `HELD wait` is
  retried and when the retries stop.

## Answer looks like

A merged PR with a test in which a fold of a closed ticket ends `HELD person`
(and `HELD wait` past its last rerun) and the person is paged once.

Found by thin-pier's session (PR #1587).
