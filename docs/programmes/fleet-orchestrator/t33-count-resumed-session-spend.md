+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A resumed session's spend counts against the budget

## Question

A resumed root session's own spend is not counted in the daily budget, and neither is a resumed driver's. Recommendation: count both from the ledger, by session id, from the time of the resume.

## Look at

`t21-tick-watches-root-sessions.md` § Resolution, t28's Resolution and the budget's session list.

## Answer looks like

The day's spend includes what a resumed root or driver spent after its resume, with a test.
