+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greensummit main-tests on 2698ea1ceb

## Question

greenlift PR #1878 (fleet-orchestrator ruddy-pirate, merged as 2698ea1ceb5969101d62b01fe33be1356210ec20) was checked only on its own feature-file lint and closed-stderr test targets. Its session reported the full suite on main as still running when it finished. Check that the `greensummit/main-tests` run for 2698ea1ceb on main completes successfully, and file a follow-up if it fails.

## Look at

- `gh run list --repo greenharness/greenlift --commit 2698ea1ceb5969101d62b01fe33be1356210ec20` and the commit's `greensummit/main-tests` status.

## Answer looks like

The `main-tests` run for 2698ea1ceb reads `conclusion: success` explicitly, or a ticket names the failing job and its sha.
