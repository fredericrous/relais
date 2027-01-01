+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greensummit main-tests on greenlift main at 1ac4ce4b69

## Question

greenlift PR #1776 (merged as 1ac4ce4b69) merged on green `greensummit/push-gate`
checks, while `main` had no `greensummit/main-tests` status yet. The lease-fence
fix was checked on the PR's head only. Check that the `main-tests` run for
1ac4ce4b69 on main completes successfully, and file a follow-up if it fails.

## Look at

- `gh run list --repo greenharness/greenlift --branch main --limit 20` for the
  `main-tests` workflow on `1ac4ce4b69`.

## Answer looks like

The `main-tests` run for 1ac4ce4b69 reads `conclusion: success` explicitly, or a
ticket names the failing job and its sha.

Also reused by the fleet-orchestrator still-chalk fold (2027-01-01): confirm the
`main-tests` run on 7758d28059 (greenlift PR #1869) the same way.

Also reused by the fleet-orchestrator bright-fiord fold (2027-01-01): confirm the
`main-tests` run on b81dcb12c4 (greenlift PR #1883, CI run 53102284337, still in
progress at the fold) the same way.
