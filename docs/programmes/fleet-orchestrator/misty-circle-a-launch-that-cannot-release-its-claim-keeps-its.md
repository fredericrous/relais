+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# a launch that cannot release its claim keeps its launch record

## Question


Filed from the leftovers of [cosmic-cart](cosmic-cart-ctrl-c-during-launch-catch-up-gives-no-hint.md) (greenlift PR #1784). When `greenlift programme launch` cannot release its claim, it still deletes its launch record, so the claim stays with a session that has no record. This was so before cosmic-cart. Should the launch keep its record when the release fails?

## Look at

- `crates/greenlift/src/cli/programme/launch.rs`, after `last_read`.

## Answer looks like

A test makes the release fail. The launch record is still there afterwards, and the failure is said.
