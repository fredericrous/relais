+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# a second signal with no git read alive still kills the process, with a subprocess test

## Question

The fix in greenlift PR #1752 (unbent-cradle) covers a second signal during a
cancelled git read. A second SIGINT with no read alive still takes the
re-raise branch of `interrupt::defer` and kills the process, but no test runs
that branch as a subprocess. Add the test: send two signals with no read alive
and assert the process ends by the second signal within a bound.

## Look at

- greenlift `crates/greenlift-core/src/procs.rs`: `interrupt::defer` and its
  re-raise branch.
- The test `a_second_sigint_in_the_grace_kills_a_git_that_ignores_sigterm`
  beside it, as the model for the subprocess harness.

## Answer looks like

A subprocess test sends two signals with no git read alive and asserts the
process exits by the second signal within a stated bound. `make check` passes.

## Resolution

gist: a subprocess test shows a second SIGINT with no git read alive kills the process within 10 s
`a_second_sigint_with_no_git_read_alive_kills_the_reap`
(`crates/greenlift/tests/programme_drive.rs`) holds a hand `programme reap` in
`git worktree remove`, sends SIGINT twice and asserts the process died of
SIGINT within 10 s with the worktree left in place. It fails with the
handler's `raise` removed. No product change.
