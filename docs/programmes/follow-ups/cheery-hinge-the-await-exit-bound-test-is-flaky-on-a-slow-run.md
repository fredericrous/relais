+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The await exit bound test is flaky on a slow runner

## Question

`await_exit_stops_at_its_bound_on_a_live_session_and_says_so_once` failed once
on `test (macos-15-intel)`: the wait took 631 ms, and the test allows less than
600 ms (`wait.bound` 400 ms plus `wait.grace` 200 ms). A rerun of the same
commit passed. Filed from cool-heron's session (2026-12-25, #1412), which did
not touch this file. How can the test show that the wait stops at its bound
without an upper limit on real time that a slow runner can miss?

## Look at

- `crates/greenlift-programme/src/programme/launch/record.rs`, the test and
  `await_exit`; the assertion that failed is at line 973.
- The sibling `await_exit_*` tests, which compare real time too, but against a
  10 s bound.
- CI run 51831209932, attempt 1, job 160240325072.

## Answer looks like

- The cause, shown by a run that fails every time under a forced delay or load,
  or a written account of what was tried.
- A fix that removes the race. A longer limit or a retry is not enough.
- 50 runs in a row pass under load, and the test is no slower.
