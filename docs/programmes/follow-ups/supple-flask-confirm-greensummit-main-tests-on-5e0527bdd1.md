+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greensummit main-tests on 5e0527bdd1

## Question


greenlift PR #1681 (merged as 5e0527bdd1) merged with no read of its
`greensummit/main-tests` result on main, so the fence-wording change was
checked on the PR's head only. Check that the `main-tests` run for 5e0527bdd1
on main completes successfully, and file a follow-up if it fails.

## Look at

- `gh run list --repo greenharness/greenlift --branch main --limit 20` for the
  `main-tests` workflow on `5e0527bdd1`.

## Answer looks like

The `main-tests` run for 5e0527bdd1 reads `conclusion: success` explicitly, or a
ticket names the failing job and its sha.
