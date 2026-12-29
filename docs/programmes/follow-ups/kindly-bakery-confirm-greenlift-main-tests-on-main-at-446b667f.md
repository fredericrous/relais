+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greenlift main tests on main at 446b667f29

## Question

The full test suite did not complete before greenlift PR #1648 merged, so main at
446b667f29 (the merge of the integration test's wall-clock assertion removal) has no
full-suite result yet. The repository is in `rnd` mode, where the full suite runs on main
after the merge. Check that the full test suite on main at 446b667f29 completes
successfully, and file a follow-up if it fails.

## Look at

- `gh run list --repo greenharness/greenlift --branch main --limit 20` for the test runs
  on `446b667f29`.

## Answer looks like

The full test suite run for 446b667f29 on main reads `conclusion: success` explicitly, or
a ticket names the failing job and its sha.
