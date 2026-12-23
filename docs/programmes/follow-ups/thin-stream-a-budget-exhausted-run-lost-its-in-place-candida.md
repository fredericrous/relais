+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A budget_exhausted run lost its in-place candidate and a docs-only push was refused

## Question

Run run-6627bb0e49ced-5b4e (f84) hit `budget_exhausted` with no check failing: host-queue time past `admission_wait_seconds` is charged to the total, so on an overloaded host a complete candidate is never verified (f273 now decides that part). Two facts are not covered there: the in-place candidate vanished from the worktree after the stop (restored from `candidate-1.patch`), and the implementation-review push guard refuses a docs-only size-handoff push of a prog branch.

## Look at

- `docs/programmes/follow-ups/f273-host-slot-overrun-outside-total.md` for what it already decides
- The in-place stop path of the runner, and `candidate-1.patch` handling
- The greenbelay implementation-review push guard (another repository) for the size-handoff push

## Answer looks like

Why the in-place candidate left the worktree and a fix that keeps it, and whether the guard should pass a docs-only size handoff.

## Done when

- The cause of the vanished candidate is found and tested.
- The guard question has an answer, filed in greenbelay if it needs a change.
