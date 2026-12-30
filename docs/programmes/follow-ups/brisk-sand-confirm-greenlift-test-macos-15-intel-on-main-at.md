+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# confirm greenlift test macos-15-intel on main at 7f53bf0380

## Question

greenlift PR #1662 (merged as 7f53bf0380) closed urban-hound. Its CI on main for
the merge commit passed on Ubuntu, Windows and lint, but `test (macos-15-intel)`
of run 52645333316 was still running when the session stopped waiting. Check that
job's conclusion on main at 7f53bf0380, and file a follow-up if it fails.

## Look at

- `gh run view 52645333316 --repo greenharness/greenlift --json conclusion,jobs` for
  the `test (macos-15-intel)` job on `7f53bf0380`.

## Answer looks like

The `test (macos-15-intel)` job of run 52645333316 reads `conclusion: success`
explicitly, or a ticket names the failing job and its sha.
