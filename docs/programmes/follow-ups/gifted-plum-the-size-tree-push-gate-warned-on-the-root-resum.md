+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the size-tree push gate warned on the root resume stop change, and its cause is unknown

## Question

Filed from the leftovers of [huge-pond](../fleet-orchestrator/huge-pond-the-root-resume-loop-stops-on-a-signal.md)'s session (greenlift PR #1621, merged as bb531b98). Its land reported the warn-only `pre-push greenspotter-size-tree` gate as failed. The gate does not block. The session did not find which function it flags, or whether the signal checks in `watch/roots.rs` caused it. Which function, file or package group does the gate flag on that change, and is it new, or already over its limit on origin/main?

## Look at

- The gate's output on the PR #1621 land (`pre-push greenspotter-size-tree`).
- `crates/greenlift/src/cli/programme/watch/roots.rs` on the merge commit bb531b98 and its parent.
- [f234](f234-heavy-rs-over-size-limits.md) and [f229](f229-over-limit-growth-push-fails.md), which cover over-limit files and the growth check.

## Answer looks like

The flagged function, file or package group is named with its line count on origin/main before and after #1621. Either the change adds a finding, and the fix or waiver is stated, or the finding predates the change and the gate's output matches [f88](f88-size-tree-gate-on-untouched-files.md)'s Resolution.
