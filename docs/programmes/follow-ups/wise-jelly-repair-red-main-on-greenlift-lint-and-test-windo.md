+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
repairs_main = true
+++
# Repair red main on greenlift: lint and test (windows-latest) since 39895b4

## Question

greenlift main has been red since 39895b41bba7e61a8622a45c6b3e22e90142f5e4
(merge of PR #1549, run 52205864840, conclusion `failure`). The red jobs are
`lint (fmt, clippy -D warnings)` and `test (windows-latest)`. Why do they
fail at that commit, and what turns main green?

## Look at

- The relais inbox line of run 96a10bc0 (2026-12-28), copied in full: `red main since 39895b4: test-windows-latest: tests failed, none named lint: failure`.
- `gh run view 52205864840 --repo greenharness/greenlift --log-failed` for
  both failed jobs: the fmt or clippy diagnostic, and the test name and panic.
- The diff of 39895b4 (PR #1549) against its parent, for what first reached
  the lint and the Windows test.
- dandy-coyote's Resolution, for the same two jobs red at an earlier sha.

## Answer looks like

A PR on greenlift that makes `lint (fmt, clippy -D warnings)` and
`test (windows-latest)` pass on main, with the cause named from the
failed-job logs. The job `conclusion` is read from the run, not from
`--exit-status`. If one job is a flake, its own ticket is filed.

## Resolution

