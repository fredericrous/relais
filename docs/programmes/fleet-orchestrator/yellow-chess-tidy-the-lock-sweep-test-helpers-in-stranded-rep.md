+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# tidy the lock sweep test helpers in stranded repository tests

## Question

limber-cork's reviews (greenlift PR #1933) left three low notes on the test helpers in greenlift `crates/greenlift/src/cli/programme/stranded/repository/tests.rs`. The session did not fix them:

- `reran_without_git_dir` takes a test name copied by hand. It could read the current thread's name instead.
- `fetch_that_takes` converts the lock path lossily.
- `touch_before` duplicates `old_lock`.

Priority: low.

## Look at
- greenlift `crates/greenlift/src/cli/programme/stranded/repository/tests.rs`: the three helpers.

## Answer looks like
`reran_without_git_dir` reads its test name from the thread, `fetch_that_takes` passes the lock path without a lossy conversion, and one helper serves both `touch_before` and `old_lock`. Behaviour is unchanged: the unit tests pass, with `GIT_DIR` set and without it.
