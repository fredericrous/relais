+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a second Ctrl-C during a programme load's git no longer ends greenlift before that git is dead.

Reproduced with pseudo-terminal tests: both the load's fetch and its other git
calls outlived the drive. Each load git now holds `interrupt::reading()`, the
fetch cuts its 2 s grace on the repeat, and the wait for a failed fetch's stderr
ends on it (`crates/greenlift/tests/programme_drive.rs`, three
`a_second_ctrl_c_*` tests). Plan:
`docs/plans/2026-12-31-second-signal-leaves-no-load-git.md`.
