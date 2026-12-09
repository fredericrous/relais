+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A wait run that ends HELD reaches the phone

## Question

The model run for a waiting headless session writes its `HELD` only to its result file, so nothing pages it. Recommendation: append it to `orchestrator/events.jsonl` in the shape t19 pages.

## Look at

`t21-tick-watches-root-sessions.md` § Resolution, `programme/watch/roots.rs` and `relais programme notify`.

## Answer looks like

A wait run's `HELD` yields one page per episode, with a test.
