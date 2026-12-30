+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# re-run clippy and the second-signal test on the old code after the review fixes

## Question

unbent-cradle (greenlift PR #1752) left two checks undone. Its session did not
re-run clippy after the last review fixes, since the pre-commit clippy check was
deferred to CI. And on the old code its test failed on the exit-code assertion,
so the git-survival assertion was never seen to fail on its own. Run clippy on
main, and run the test against the pre-fix `procs.rs`, to settle both.

## Look at

- greenlift PR #1752, and its `procs.rs` change.
- The test `a_second_sigint_in_the_grace_kills_a_git_that_ignores_sigterm`
  and its assertions.

## Answer looks like

Clippy over the workspace exits 0 on main. The test, run against the pre-fix
`procs.rs`, fails on the git-survival assertion as well as the exit code, or
the Resolution records that it does not.
