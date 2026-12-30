+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# confirm greenlift main tests on main at c4e0157a59

## Question

Filed from the answer of [wiry-plaza](../fleet-orchestrator/wiry-plaza-programme-reap-run-by-hand-defers-no-signal-and.md) (greenlift PR #1753, merged as c4e0157a59). Before the last rebase, the session ran all 124 `programme_drive` tests. After it, the session ran clippy and the reap tests. It did not read main's full-suite run after the merge, and run 52854824104 was still running when this fold was made.

## Look at

- The greenlift `main` CI run on c4e0157a59 (run 52854824104): read the `conclusion` of each job, the Intel macOS job included.

## Answer looks like

Each job of the `main` run on c4e0157a59 reads success. A failure is named with its job and test, and filed in the follow-ups map.
