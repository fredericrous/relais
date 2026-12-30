+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greensummit main-tests on 333190b7bc

## Question

greenlift PR #1671 (merged as 333190b7bc) merged with no read of its
`greensummit/main-tests` result on main, so the lease-fence change was checked
on the PR's head only. Check that the `main-tests` run for 333190b7bc on main
completes successfully, and file a follow-up if it fails.

## Look at

- `gh run list --repo greenharness/greenlift --branch main --limit 20` for the
  `main-tests` workflow on `333190b7bc`.

## Answer looks like

The `main-tests` run for 333190b7bc reads `conclusion: success` explicitly, or a
ticket names the failing job and its sha.
