+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a test holds the line a real drive pass says when it starts again a ticket whose recorded start never ran

`a_real_pass_says_a_parked_start_never_ran`, in
`crates/greenlift/src/cli/programme/drive/fleet/tests.rs`, runs one real prepare
and walk over a parked branch whose recorded start never ran. It asserts the
launch and the whole line `say_restart` prints. It fails when that wording
changes and when the call in `drive/start.rs` is removed. The dry-run test and
the product code are unchanged. Plan:
[2026-12-31-real-pass-restart-wording-tested](../../plans/2026-12-31-real-pass-restart-wording-tested.md).
