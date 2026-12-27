+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# hold counts are shared between hosts driving one map

## Question

Found by quaint-candle's run. Hold counts are kept per host in `events.json`; a second machine driving the same map would count from zero. Decide whether to share them (decide with the recommended option, ADR-0080) and do it.

## Answer looks like

A merged relais PR with a test.
