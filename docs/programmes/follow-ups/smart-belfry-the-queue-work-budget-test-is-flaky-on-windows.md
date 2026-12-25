+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The queue work budget test is flaky on windows

## Question

`runner::tests::budgets::a_queue_does_not_spend_the_work_budget` failed once
on windows-latest and passed on a rerun of the same commit. The one-second
work budget was exhausted with `suspended_ms` 0. The pull request (#1358)
changed no Rust. Is the queue time not counted as suspended, or is one second
too short for a slow Windows runner?

## Look at

- `crates/relais/src/runner/tests/budgets.rs:99`.
- Run 51608545984, attempt 1, job 159514828220.

## Answer looks like

- The cause, shown by a run that fails every time under a forced ordering or
  load, or a written account of what was tried.
- A fix that removes the race. A longer timeout or a retry is not enough.
- 50 runs in a row pass under load.
