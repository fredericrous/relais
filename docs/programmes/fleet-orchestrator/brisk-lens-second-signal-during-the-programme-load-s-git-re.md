+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# second signal during the programme load's git read can end greenlift and leave git running

## Question

From the review of greenlift PR #1809 (placid-bat), not reproduced: a second
Ctrl-C during the programme load's fetch, or another of its `git` calls, can end
greenlift, and that `git` may keep running. Reproduce it with a pseudo-terminal
test, then make the second signal wait for the read to end, or kill its group
before greenlift exits.

## Look at

- greenlift `crates/greenlift-core/src/procs.rs`: the second-signal path and the
  `reading()` guard.
- The programme load's fetch and its other `git` calls.

## Answer looks like

A pseudo-terminal test in which a second Ctrl-C leaves no `git` running after
greenlift exits, and the test passes.

