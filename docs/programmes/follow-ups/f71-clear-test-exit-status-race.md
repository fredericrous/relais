+++
type = "task"
mode = "afk"
status = "open"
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
