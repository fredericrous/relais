+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2027-01-15"
+++
# Measure the worktree budget after a month of runs

## Question

f200 names three signals that show whether the worktree budget works: the
`worktree_budget` episodes (a pass that stopped at the cap), the `disk_low`
events (a pass stopped by the disk floor), and `ticket_held` events with
`pushed: false` (a held report whose branch is not on origin). Nothing reads
them on a schedule, so each would be noticed only by hand, as f108's reopen
trigger was.

On the due date, count the three signals in `orchestrator/events.jsonl` since
PR #1119 merged, and file a follow-up if `pushed: false` holds are still
seen. Should a standing measure be added instead, as a reporting line in the
drive? That is the person's call once the count is in.

## Look at

- `orchestrator/events.jsonl`: the `worktree_budget`, `disk_low` and
  `ticket_held` events.
- f16 and f75: dated measurement tickets with a `due` date, the pattern used here.
- f108's Question: a reopen trigger with no watcher.

## Answer looks like

On 2027-01-15 this ticket records the three counts since PR #1119, and names
any `pushed: false` hold seen after it merged.
