+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# A driver clear test times out waiting for t2 to start

## Question

`a_driver_clears_with_three_running_and_the_next_one_adopts_them` can time out at `waiting for t2 to start` (`crates/relais/tests/programme_clear.rs:194`), which fails a whole relais verification. Seen in stormy-stork's session (2026-12-25). f71 fixed another race in the same test (exit status); this is a start wait, not the exit status.

## Look at

- `crates/relais/tests/programme_clear.rs:194`, the wait.
- f71-clear-test-exit-status-race.md, for what was already fixed and its 200-run count.
- What starts t2 in the test and what the wait reads, under load.

## Answer looks like

- The cause, shown by a run that fails every time under a forced ordering or load, or a written account of what was tried.
- A fix that removes the race; a longer timeout alone is not enough.
- 200 runs in a row pass under load, with no slower a test.
