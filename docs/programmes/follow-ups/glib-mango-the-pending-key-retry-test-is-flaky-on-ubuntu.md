+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The pending key retry test is flaky on ubuntu

## Question

`a_pending_key_with_no_process_is_retried_once` failed once on
ubuntu-latest and passed on a rerun of the same commit. The second pass
reported t2 and t3 but no `event done t1`. The pull request (#1358) changed
no Rust. Why can the second pass miss t1?

The same test also fails on `macos-15-intel`, in runs 52729466206 and
52735899272. Both times the second pass missed `event done t1`, as here.

## Look at

- `crates/relais/tests/programme_drive.rs`, the test of that name.
- Run 51608545984, job 159514828185.

## Answer looks like

- The cause, shown by a run that fails every time under a forced ordering or
  load, or a written account of what was tried.
- A fix that removes the race. A longer timeout or a retry is not enough.
- 50 runs in a row pass under load.
