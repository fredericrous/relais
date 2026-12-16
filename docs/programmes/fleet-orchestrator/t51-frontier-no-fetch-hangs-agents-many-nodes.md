+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The tick's frontier for agents-many-nodes does not hang

## Question

Filed from [t44](t44-first-real-reap-run-frees.md)'s Resolution. On 2026-12-16 the launchd tick (pid 88427) sat for over 75 minutes in `relais programme frontier .../agents-many-nodes --json --no-fetch`, so that pass reached no reap and no launch. Why does `frontier --no-fetch` take that long for this map, and how does the tick bound each probe so one map cannot stall the pass?

## Look at

- `relais programme frontier <map> --json --no-fetch` for agents-many-nodes, timed.
- The tick's per-map calls in `crates/relais/src/programme/`.

## Answer looks like

A merged change with a test, and a Resolution stating what the report or log now shows.
