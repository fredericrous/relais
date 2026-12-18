+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Bump-to-launch latency and stale entries are not measured

## Question

Filed from f205's Resolution (named-ticket-priority, 2026-12-17, PR #1161). `programme drive --dry-run` against a real remote was not run (drive tests cover it). A weekly measure of bump-to-launch latency and stale entries is missing.

## Look at

- `events.jsonl` `ticket_bumped` and `ticket_bump_launched` events

## Answer looks like

A dry-run against a real remote with its result, and a measure (command or doc) of bump-to-launch latency and stale entries.
