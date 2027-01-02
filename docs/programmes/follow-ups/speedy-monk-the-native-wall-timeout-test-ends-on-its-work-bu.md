+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The native wall timeout test ends on its work budget

## Question

`runner::tests::native::an_agent_that_never_stops_ends_at_the_wall_timeout`
failed on `test (macos-15-intel)` on `main` (2026-12-25). It expects an
interrupted run and got `BudgetExhausted`, cause `Work { suspended_ms: 0 }`.
The test gives the run one second of wall time, and the attempt gets what is
left of it. Did the second run out before the attempt started, so that the
work budget ended the run first? smart-belfry's test also has a one-second work
budget and ends the same way; check whether one cause explains both.

It also failed on `test (windows-latest)` on `main` at ffb4a45a6b (CI run
53118703118, job 164488901819), with `BudgetExhausted` where an interrupted
run was expected (from secure-acorn, PR #1948). So it is not macOS-only.

## Look at

- `crates/relais/src/runner/tests/native.rs`, the test and `interrupted_detail`.
- smart-belfry, the queue work budget test.
- CI run 51846977054, job 160290815488.
- CI run 53118703118, job 164488901819 (Windows).

## Answer looks like

- The cause, shown by a run that fails every time under a forced delay or load,
  or a written account of what was tried.
- A fix that removes the race. A longer limit or a retry is not enough.
- 50 runs in a row pass under load, and the test is no slower.
