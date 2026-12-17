+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Settle test for `ticket_held.pushed` and the "held, unpushed" line

## Question

f200 added `pushed` to the `ticket_held` event (a lower bound: the ref as
last fetched). An unpushed hold prints the `git -C <worktree> push` command
to run. Only the `pushed()` function itself has a test. Nothing checks that
a settled hold carries `pushed` into `events.jsonl`, or that the
"held, unpushed" line appears in the pass output.

Should a test drive a held ticket through settle and assert both the event
field and the printed line?

## Look at

- `pushed()` and the `ticket_held` event writer in
  `crates/greenlift-programme/src/programme/`.
- The "held, unpushed" output line in `cli/programme/drive.rs`.
- f200's Resolution, item 2 and its follow-up list.

## Answer looks like

A settle test on a held ticket whose branch is not on origin writes
`pushed: false` to `events.jsonl` and prints the `git -C ... push` line. The
same test with a pushed branch prints no such line.
