+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# close-gander's land warned on the size gate, and which function it flags is unknown

## Question

Filed from the leftovers of [close-gander](../fleet-orchestrator/close-gander-a-launch-record-maps-to-a-process-state-in-its-o.md)'s session (greenlift PR #1666, merged as fb85a7cd9f). Its first push ran `amont land`, which printed that the size gate on the branch tree did not pass. The push went through, since size signals only warn (ADR-0121). The session did not find which size signal it flagged. Which function, file or package group does the gate flag on that change, and is the finding new, or already over its limit on origin/main?

## Look at

- The gate's output on the PR #1666 land.
- Peers: [gifted-plum](gifted-plum-the-size-tree-push-gate-warned-on-the-root-resum.md) (the same warn-only gate on another land; its cause is unknown too) and [f88](f88-size-tree-gate-on-untouched-files.md).

## Answer looks like

The flagged function, file or package group is named with its line count on origin/main before and after #1666. Either the change adds a finding, and the fix or waiver is stated, or the finding predates the change and the gate's output matches f88's Resolution.
