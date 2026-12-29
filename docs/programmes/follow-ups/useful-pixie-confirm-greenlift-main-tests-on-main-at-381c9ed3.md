+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greenlift main tests on main at 381c9ed365

## Question

The full test suite did not run before greenlift PR #1645 merged, so main at
381c9ed365 (the merge of the stranded pass's error causes) has no full-suite
result yet. The repository is in `rnd` mode, where the full suite runs on main
after the merge. Check that the full test suite on main at 381c9ed365 completes
successfully, and file a follow-up if it fails.

## Look at

- `gh run list --repo greenharness/greenlift --branch main --limit 20` for the
  test runs on `381c9ed365`.

## Answer looks like

The full test suite run for 381c9ed365 on main reads `conclusion: success`
explicitly, or a ticket names the failing job and its sha.
