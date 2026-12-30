+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# say_restart's real-pass wording is tested

## Question

murky-hearth's review left one low finding open: only the dry-run wording of
`say_restart` is asserted in a test. The real-pass wording has no test, so a
change to it would pass unseen. Add the test.

## Look at

- `say_restart` in the drive code, and the dry-run test that asserts its
  wording.

## Answer looks like

A test that asserts the real-pass wording of `say_restart`, and that fails if
that wording changes. The dry-run test stays as it is.
