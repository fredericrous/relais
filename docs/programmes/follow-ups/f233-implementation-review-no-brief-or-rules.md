+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The implementation review runs with no brief and no active rules

## Question

Filed from [f156](f156-place-zero-on-admission-lock-miss.md)'s final answer (PR #1059). The implementation review of PR #1059 gave approve-with-changes on all three rounds, but it had no brief and no active rules, so it checked no rules and no scope. Should the worktree-task F4b implementation review receive the plan's brief and the repository's active rules, and who decides the brief's shape?

## Look at

- The `implementation-review` launch in `worktree-task` (F4b): what it passes as the `<<<TREE repo=… sha=…>>>` block.
- The implementation-review agent's tool list and its reports on PR #1059's three rounds.

## Answer looks like

A reviewer launch that carries the plan's brief and the repository's active rules, shown in one review run's report naming the rules it checked; or a written choice to keep the review diff-only, with the reason.
