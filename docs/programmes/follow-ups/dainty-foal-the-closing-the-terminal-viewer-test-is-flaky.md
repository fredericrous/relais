+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The closing-the-terminal viewer test is flaky

## Question

`closing_the_terminal_ends_the_viewer_within_a_second` failed once on main's ubuntu CI after v0.126.2 and passed on rerun. Find the race and remove it; a longer timeout is not enough.

Again on 2026-12-26 on a loaded macOS host, at `crates/greenlift/tests/programme_graph_tty.rs:320`
(`run-663901d4df937-3a5f`, `logs/attempt1-cmd6.log`); the change under test did not touch the viewer.

Again on 2027-01-01 on a loaded macOS host (`run-663f5f5c46f0a-27eb`, which it ended as
`blocked`); the test passed 6 of 6 alone.

## Answer looks like

- The cause, or a written account of what was tried.
- 50 runs in a row pass under load.
