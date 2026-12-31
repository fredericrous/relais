+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# a failed exit with only stdout flakes on Ubuntu: Text file busy on the fake gh

## Question

`cli::programme::ci_gh::tests::a_failed_exit_with_only_stdout_held_reports_stderr`
failed on Ubuntu on greenlift main at 5f27bcf449 (run 52883658109) at
`crates/greenlift/src/cli/programme/ci_gh.rs:612` with `gh could not start:
Text file busy (os error 26)`. The test starts its fake `gh` script while the
file is still open for writing (an ETXTBSY race). Make the test's script
writer wait out the busy file, as `copy_executable` now does for the copied
binary, or prime the script the way `prime_script` does for the owner-record
test (f197). Decide the fix from the code; the test's behaviour does not change.

A second test of the same module, `a_failed_exit_with_stderr_held_says_the_status`,
failed on `test (ubuntu-latest)` in main's CI run 52888897233; check it for
the same race and fix it with this one.

## Look at

- `crates/greenlift/src/cli/programme/ci_gh.rs:612` and the fake `gh` script
  helper in the same test module.
- The fix for the same race in `copy_executable` (repo greenlift, plan
  `docs/plans/2026-12-31-copied-binary-waits-out-busy.md`).
- `docs/programmes/follow-ups/f197-owner-record-test-etxtbsy.md` (closed; the
  same race in another test's script writer).
- The existing red-main ticket `hearty-pebble` concerns another test and is
  closed; this failure is not part of it.

## Answer looks like

The test no longer fails with `Text file busy` on Linux: its fake `gh` script
is written and executed without the race, a red-first test or a repeated run
shows it, and the test passes on Ubuntu CI. Its Resolution names the change.

## Resolution

