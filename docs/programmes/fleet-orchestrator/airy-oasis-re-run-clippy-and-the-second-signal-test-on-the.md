+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: clippy exits 0 on main, and the pre-fix `procs.rs` fails the git-survival assertion on its own, 3 runs of 3.

Measured 2026-12-31 on macOS (cargo 1.94.1). No code changed.

- **Clippy.** `cargo clippy --workspace --all-targets -- -D warnings` on main at
  ed15ae3ed7, from an empty target directory: exit 0.
- **The test as written, old code.** The tree of PR #1752's merge (d7c207a78f)
  with `crates/greenlift-core/src/procs.rs` from its first parent: it fails on
  the exit-code assertion (`left: None, right: Some(130)`, a death by signal)
  and stops there, so the later assertions never run.
- **The git-survival assertion, old code.** Same tree, with the exit-code and
  700 ms assertions taken out of the test in a scratch worktree: it fails with
  `still running: [<pid>]` in 3 runs of 3. The drive had ended by signal about
  25 ms after the second SIGINT and left its `git` stand-in running.
- **The test as written, main** (ed15ae3ed7): passes.

So the survival assertion does catch the defect; on the old code it is only
masked by the exit-code assertion before it. The test stays as it is.
