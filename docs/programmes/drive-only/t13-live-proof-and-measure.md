+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t06-skill-drive-only", "t15-ready-ticket-waited-a-day", "t07-next-claim-names-a-drive", "t09-worktree-task-handoff-drive", "t11-driver-clears-anywhere", "t18-changelog-fragments"]
repos = ["relais"]
+++
# Drive a real programme and measure it

## Question

Drive a real programme with the new loop and measure it against the agents-many-nodes drive: peak concurrent tickets, effective parallelism (sum of ticket spans over wall time; t10 could not reproduce the map\'s earlier 0.49 and got about 2.1 from the same spans, so state the span definition first and recompute the baseline with it) and the minutes between the last merge of a wave and the next claim. The programme should hold a diamond so two tickets must overlap.

## Look at

- The Resolution of t03 and t10 for the method and the baseline.
- `relais programme list` for a programme with a diamond and at least 4 ready tickets.

## Answer looks like

The three figures before and after, the relay log showing the clears with no `disarm`, and one line: parallelism at or above 1.0 and peak at the cap, or the cause that held it down, filed as a ticket.

## Resolution
