+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Bump diagnostics hide causes and `state_of` is untested

## Question

Filed from f205's Resolution (named-ticket-priority, 2026-12-17, PR #1161). `ticket_bump_failed` is journalled once per tick for a persistent failure; `parse_file` and `unreadable()` hide the cause of a skipped queue file; `state_of` has no Unknown/Gone unit test.

## Look at

- the bump queue code behind `relais programme bump`

## Answer looks like

The journal dedupes a persistent failure, a skipped file names its cause, and `state_of` has Unknown and Gone unit tests.
