+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Measure the worktree budget each week

## Question

f200 names three signals that show whether the worktree budget works: the
`worktree_budget` episodes (a pass that stopped at the cap), the `disk_low`
events (a pass stopped by the disk floor), and `ticket_held` events with
`pushed: false` (a held report whose branch is not on origin). Nothing reads
them on a schedule. Each would be noticed only by hand, as f108's reopen
trigger was.

Should the weekly week count (the `week-count` measure already in
`orchestrator/events.jsonl` reporting) include these three counts, and
should a rise in `pushed: false` holds page the person?

## Look at

- `orchestrator/events.jsonl`: the `worktree_budget`, `disk_low` and
  `ticket_held` events.
- The week count in the drive's reporting, and how f16 and f75 added counts
  to it.
- f108's Question: a reopen trigger with no watcher.

## Answer looks like

A week count run over a fixture events file prints the three counts. A
fixture with one `pushed: false` hold makes the week count name it. Before
the change, the count omits all three.
