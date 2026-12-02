+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2026-12-23"
+++
# Count claims `--end-dead` freed that their session took back

## Question

`relais programme watch --end-dead` (drive-only t20) frees a `dead` session's claims. A false `dead` frees a live session, which then claims its ticket again. How many claims did it free, and how many did the same session re-take within 10 minutes? t22 runs `--end-dead` unattended only while that count is 0.

## Look at

- `<state dir>/claims/log.jsonl`: `release` lines from `--end-dead` and `create` or `refresh` lines of the same session and ticket after them.
- The `freed` and `skipped` stderr lines t22 keeps.

## Answer looks like

Freed count, re-taken count, and the verdict: keep unattended `--end-dead`, or roll it back (any re-take).
