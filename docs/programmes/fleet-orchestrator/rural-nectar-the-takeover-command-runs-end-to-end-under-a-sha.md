+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the takeover command runs end to end under a shared primary

## Question

From jade-grouse (greenlift PR #1634): run `greenlift native lease-fence` and the takeover end to end under a shared primary. This needs a node with external state, so it waits for one; name the node and the commands in the Resolution.

## Look at

- jade-grouse's Resolution and plan `docs/plans/2026-12-29-lapsed-lease-takeover.md`.

## Answer looks like

The change lands with a test or check that fails without it.
