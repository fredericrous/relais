+++
type = "task"
mode = "afk"
status = "closed"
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

gist: relais-primary's `schema:`, `database:`, `handle:` and `reconnect failed:` lines print the SQLSTATE and message Postgres sent, or the I/O error's own cause.

- **The line.** A failed schema step prints `relais-primary: schema: 23505 <message>`.
  The server error's detail and hint are never printed: they can quote row values.
- **No server answer.** The error's words are followed by its source only when that
  is an I/O error (`Connection refused`): any other source can quote the
  connection string, so a missing password still reads `invalid configuration`.
- **Proof.** Three start-up tests in relais-fabric `crates/primary/tests/signals.rs`
  force each case with the real binary; all three fail with `main`'s `main.rs`.
- **Live.** relais-fabric #39. Not released: the next relais-fabric release carries it.

Plan: [2026-12-29-schema-line-names-cause](../../plans/2026-12-29-schema-line-names-cause.md).
