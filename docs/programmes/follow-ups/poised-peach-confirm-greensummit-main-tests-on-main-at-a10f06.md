+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greensummit/main-tests on main at a10f062f

## Question

greenlift PR #1602 (merged as a10f062f) merged while no
`greensummit/main-tests` status was on main, so the fix to `renew` was checked
on the PR's head only. Check that the `main-tests` run for a10f062f on main
completes successfully, and file a follow-up if it fails.

## Look at

- `gh run list --repo greenharness/greenlift --branch main --limit 20` for the
  `main-tests` workflow on `a10f062f`.

## Answer looks like

The `main-tests` run for a10f062f reads `conclusion: success` explicitly, or a
ticket names the failing job and its sha.
