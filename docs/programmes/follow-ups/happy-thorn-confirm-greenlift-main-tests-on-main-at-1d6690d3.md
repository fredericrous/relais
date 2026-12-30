+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# confirm greenlift main tests on main at 1d6690d3

## Question

Filed from the answer of [ashen-garlic](../fleet-orchestrator/ashen-garlic-stranded-and-list-print-later-lines-of-a-multi-l.md) (greenlift PR #1751, merged as 1d6690d3da). Its session ran the targeted tests and clippy before the push, but the full greenlift suite runs on main after the merge (the rnd-mode push skips the cargo tests), and the session did not wait for that run.

## Look at

- The greenlift `main` CI run on 1d6690d3da: read its `conclusion` for each job, including the Intel macOS job.

## Answer looks like

Each job of the `main` run on 1d6690d3da reads success. A failure is named with its job and test, and filed in the follow-ups map.
