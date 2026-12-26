+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a_bounded_run_ends_an_orphaned_git test is flaky in a full run

## Question

`a_bounded_run_ends_an_orphaned_git_and_names_no_leftover`
(`crates/relais/src/cli/programme/drive.rs`) failed once in the full
relais test run with `timed out after 5 s (error: sleep 600 died of signal 15)`
where `timed out after 5 s` was expected, then passed every rerun (9 reruns
alone). Find the race that lets the bounded run's kill land before the
orphaned git is reaped, or the assertion read the wrong error, and make the
test deterministic. From the relaunch-sigint and worktree-ticket session
(PR #1470, jaunty-orbit).

## Look at

- `crates/relais/src/cli/programme/drive.rs`: the test and the bounded-run
  path that ends the orphaned child.
- The failing output quoted above, from the full run on PR #1470's branch.

## Answer looks like

- The test passes in 20 consecutive runs under a full `cargo test` run, with
  no sleep-based timing that depends on machine load.
- The cause is written in the ticket's Resolution, with the fix's commit.
