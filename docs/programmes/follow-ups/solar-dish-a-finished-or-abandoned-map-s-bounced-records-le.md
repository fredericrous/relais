+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a finished or abandoned map's bounced records leave the digest (unverified)

## Question

Found by quaint-candle's run, unverified. A finished or abandoned map with `ticket_bounced` records may stay in the digest for good. Verify, then drop them when the map is done or abandoned.

## Answer looks like

A merged relais PR with a test.
