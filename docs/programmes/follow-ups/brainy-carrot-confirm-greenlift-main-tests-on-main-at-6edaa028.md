+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greenlift main tests on main at 6edaa02806

## Question

The full test suite did not run before greenlift PR #1607 merged, so main at
6edaa02806 (the merge of the lease lost next line) has no full-suite result
yet. Check that the full test suite on main at 6edaa02806 completes
successfully, and file a follow-up if it fails.

## Look at

- `gh run list --repo greenharness/greenlift --branch main --limit 20` for the
  test runs on `6edaa02806`.

## Answer looks like

The full test suite run for 6edaa02806 on main reads `conclusion: success`
explicitly, or a ticket names the failing job and its sha.
