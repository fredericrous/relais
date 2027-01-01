+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greenlift main lint on 8301299 after a cancelled run

## Question

The inbox line `2027-01-01 69f94c47 red main since 8301299: lint: cancelled` was raised during greenlift PR #1878 (ruddy-pirate), before that PR merged as 2698ea1ceb. The description says the lint job was cancelled, not that it failed. Check the `lint` job on the greenlift main commit 8301299 and say whether it passed, failed, or was cancelled unstarted; file a repair ticket only if it failed.

## Look at

- `gh run list --repo greenharness/greenlift --commit 8301299` (resolve the full sha first) and the `lint` job's `conclusion` on that run.
- The repository's red-main and macos-latest "not acquired by Runner" notes before calling a cancelled job a failure.

## Answer looks like

The `lint` job on 8301299 reads `conclusion` explicitly, with the sha, and a ticket names the failing job only if it failed.
