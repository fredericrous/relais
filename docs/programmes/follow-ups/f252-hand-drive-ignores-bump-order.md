+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A hand `programme drive <slug>` can take a slot before a bumped ticket

## Question

Filed from f205's Resolution (named-ticket-priority, 2026-12-17, PR #1161). Only the tick's order is bumped-first; a hand `programme drive <slug>` of another map can still take the free slot ahead of a bumped ticket. Should it yield to the queue?

## Look at

- `relais programme drive` and the bump phase in the drive pass

## Answer looks like

Either hand drive yields to a ready bumped ticket, with a test on a full host, or a reason it must not.
