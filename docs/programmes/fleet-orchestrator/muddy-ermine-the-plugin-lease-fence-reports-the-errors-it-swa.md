+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the plugin lease-fence reports the errors it swallows

## Question

From jade-grouse (greenlift PR #1634): the plugin's fence in `lease-fence.ts` swallows errors without saying anything, in its default branch and its catch blocks. Make each say what failed.

## Look at

- jade-grouse's Resolution and plan `docs/plans/2026-12-29-lapsed-lease-takeover.md`.

## Answer looks like

The change lands with a test or check that fails without it.
