+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greensummit main-tests on 80904711

## Question

greenlift PR #1868 (fleet-orchestrator cedar-rose, merged as 80904711383a797904024c79459bf582889e0f65) was checked only on its own test targets (`programme_capacity`, `programme_drive`, the `programme::` unit tests). The session did not wait for the full suite on main. Check that the `greensummit/main-tests` run for 80904711 on main completes successfully, and file a follow-up if it fails.

## Look at

- `gh run list --repo greenharness/greenlift --commit 80904711383a797904024c79459bf582889e0f65` and the commit's `greensummit/main-tests` status.

## Answer looks like

The `main-tests` run for 80904711 reads `conclusion: success` explicitly, or a ticket names the failing job and its sha.
