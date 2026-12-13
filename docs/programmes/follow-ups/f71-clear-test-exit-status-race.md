+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A race in the clear test's exit status

## Question

The v0.106.0 release run (47963976528) failed once at "the suite passes on
the tagged commit". The commit had passed on main, on the PR and on every
platform job. The failing assertion was
`crates/relais/tests/programme_clear.rs:259`,
`a_driver_clears_with_three_running_and_the_next_one_adopts_them`:
`end["exit"]` was `null` where `0` was expected ("the detaching shell wrote
the exit status").

`programme wait` seems to read the launch's report before the detaching
shell has written the exit status. Find out whether `wait` can return before
the status is on disk. If it can, make it wait for the status, or say why
`exit: null` is a valid answer and make the test accept it.

## Look at

- `crates/relais/tests/programme_clear.rs` (around line 245)
- the `programme wait` code path and the detaching launcher shell

## Answer looks like

A PR that removes the race, or makes the test state the order it relies on,
with the test run in a loop (for example 200 times) and no failure.

## Resolution

gist: `programme wait` could report before the status was on disk; it now waits for it (`record::await_exit`), up to 30 s while the session runs and 2 s once it is gone.

The race was real. `wait` ends its poll once the result file holds a
report (`record::judge`), then read `<session>.exit` once. The session
prints its result and then exits, and the detaching shell writes the status
only after `wait "$c"` returns. A poll that landed between the two read an
empty file and gave `exit: null`. `exit: null` is not a valid answer, because
`settle` reads the exit to drop the `DONE` of a session that exited non-zero.

The fix is in `crates/relais/src/programme/launch/record.rs` (`await_exit`)
and is called from `wait_command`. A live session gets one stderr line after
1 s. A report left with no status gets a `relais: warning: … its report is
unchecked` line. `launch`'s own wait (`DetachedSession::try_end`) already
waited on the `.exit` file.

Found on the way: `launch` marks any `RELAIS_LAUNCHER` launch `actor = true`,
even when the local detaching shell runs it. So the fix keys on the exit
file existing, not on `actor`. Filed as [f107](f107-launch-actor-flag-set-by-local-launcher.md).

Evidence:
- `wait_reports_the_exit_status_of_a_session_that_lingers_after_its_result`
  uses a fake that sleeps 3 s between its result and its exit. It fails
  with `exit` null on the old `wait` and passes with the fix.
- `a_driver_clears_with_three_running_and_the_next_one_adopts_them` was run
  200 times on the fix; the count is in the PR.
