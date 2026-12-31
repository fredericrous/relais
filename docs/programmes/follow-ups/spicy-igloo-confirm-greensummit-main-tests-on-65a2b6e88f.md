+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greensummit main-tests on 65a2b6e88f

## Question


Filed from the answer of [shrewd-spruce](../fleet-orchestrator/shrewd-spruce-a-timed-out-takeover-claim-still-names-the-node.md) (greenlift PR #1766, merged as 65a2b6e88f). The full test run on main had not posted a result when its session checked; the `CI` run on 65a2b6e88f was still in progress at the fold.

## Look at

- The greenlift `main` CI run on 65a2b6e88f and the `greensummit/main-tests` status: read each job's `conclusion`, including the Intel macOS job.

## Answer looks like

Each job of the `main` run on 65a2b6e88f reads success. A failure is named with its job and test, and filed in the follow-ups map.
