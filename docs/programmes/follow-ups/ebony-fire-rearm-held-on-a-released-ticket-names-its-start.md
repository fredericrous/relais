+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# rearm --held on a released ticket names its start; unreadable events.json prints next after error

## Question

Found by quaint-candle's run. `rearm --held` on a ticket already released with no holds does not say when it will start. The refusal for an unreadable `events.json` prints its `next:` line before the error; the error should come first.

## Answer looks like

A merged relais PR with a test.
