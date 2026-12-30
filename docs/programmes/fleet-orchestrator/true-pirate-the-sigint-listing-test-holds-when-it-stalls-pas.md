+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# the SIGINT listing test holds when it stalls past the lock wait

## Question

Filed from the fold of
[sure-lark](sure-lark-the-sigint-listing-test-waits-on-the-lock-not-50.md)
(greenlift PR #1746, 2026-12-30). Its Resolution leaves one case uncovered
(rule `tests.holds-under-load`): `a_list_that_cannot_be_written_is_still_said_under_sigint`
in `crates/greenlift/tests/programme_drive.rs` now sends SIGINT once
`greenlift: the list of repositories is in use; waiting up to 2 s` appears,
but the listing gives up its wait 2 s after it starts, about 1.7 s after the
line. A test process stalled longer than that between reading the line and
sending the signal signals a drive that already gave up the wait, and the
test fails although the code is right.

Make the test hold under that stall: for example let the test lengthen the
wait ceiling (a test-only setting), or keep the lock held and assert on
something that does not depend on the signal landing inside the wait.

## Look at

- `Repos::update` and its 2 s lock-wait ceiling, and the 250 ms
  `in use; waiting` line added by PR #1746.
- `a_list_that_cannot_be_written_is_still_said_under_sigint` in
  `crates/greenlift/tests/programme_drive.rs`.

## Answer looks like

With a forced delay of 3 s between seeing the line and sending SIGINT, the
test still passes; it passes 20 runs in a row with the host loaded.
