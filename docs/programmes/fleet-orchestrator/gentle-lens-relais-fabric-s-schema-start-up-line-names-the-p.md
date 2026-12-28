+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais-fabric"]
+++
# relais-fabric's schema start-up line names the Postgres cause

## Question

When relais-fabric's primary fails to apply its schema at start-up, it prints
`schema: db error` and nothing more, so the log does not say what Postgres
refused. Print the Postgres message and its SQLSTATE in that line.

Filed by the fold of famed-cup (its leftovers, 2026-12-28).

## Look at

- relais-fabric `crates/primary/src/main.rs`, where the start-up line is
  printed, and the error type `Store::new` returns.
- famed-cup's Resolution: the race it fixed showed up only as this line.

## Answer looks like

A failed schema step prints a line that holds the Postgres message and its
SQLSTATE (for example `23505`), with a test that forces a schema failure and
reads the line.

## Resolution

