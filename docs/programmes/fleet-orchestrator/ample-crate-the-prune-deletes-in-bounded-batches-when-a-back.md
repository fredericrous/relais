+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais-fabric"]
+++
# The prune deletes in bounded batches when a backlog passes 1 s

## Question

dark-cliff's prune stops each statement at 1 s. A backlog too large to
delete within 1 s would roll back every time and never shrink. Delete in
bounded batches so each read makes progress, if such a backlog appears.

Filed by the fold of dark-cliff (its leftovers, 2026-12-27).

## Look at

- dark-cliff's Resolution ("The read still answers").
- relais-fabric `crates/primary/src/lib.rs` (the prune), `crates/primary/tests/prune.rs`.

## Answer looks like

A test on a real Postgres whose prunable backlog takes more than 1 s in one
statement: successive reads shrink it below 1 MB, and no read fails.

## Resolution

gist: each read's prune deletes one bounded batch (100 tickets, 5,000 older audit rows), so a backlog past one 1 s statement shrinks read by read.

decided-by: agent (ADR-0080); reopen: set status = "open" in this file.

- **The batch.** A read takes up at most 100 droppable tickets (`ORDER BY resource
  LIMIT 100`, `SKIP LOCKED`) and deletes at most 5,000 of their older audit rows.
  Their records go only when fewer than 5,000 were deleted, so a record never
  goes before its audit, and a full batch's tickets are taken up again by a later
  read while the programme is past 1 MB.
- **Each statement stays short.** The 1 MB test is a running total that stops at
  the first row past 1 MB, probing `audit` per resource through `audit_resource`;
  the newest row of each resource is one backward index probe; the delete reads
  the primary key. With 1,000,000 newer rows of other resources, a warm read took
  115 to 176 ms. The first read after the 2,000,000-row insert, on a cold table,
  committed, but the EXPLAIN of its size scan took 918 ms, close to the 1 s stop.
- **Proof.** `a_backlog_past_one_statement_shrinks_read_by_read` in relais-fabric
  `crates/primary/tests/prune.rs`, on a real Postgres: 200 tickets x 500 audit
  rows, deletes slowed 20 µs a row by a statement trigger. Main's one-statement
  delete fails on 57014; then every read's prune commits, none drops more than
  100 records, and reads go on until the programme is under 1 MB. On main's
  `prune.rs` the same test fails at read 1.
- **Log.** A full batch's line ends `; a full audit batch, its records kept for a
  later read past 1 MB`.
  A `57014` line that repeats for one programme means a batch still passes 1 s:
  lower `BATCH_TICKETS` or `BATCH_AUDIT` in `prune.rs` and release fabric.
- **Limits.** One batch a read: a backlog of N older audit rows over T tickets
  takes at most about N / 5,000 + T / 100 reads, fewer once under 1 MB.
  The guard on the early stop is a hand check (in the plan), not the committed test.
- **Live.** Not released: the next relais-fabric release carries it.

Plan: [2026-12-28-prune-in-bounded-batches](../../plans/2026-12-28-prune-in-bounded-batches.md).
