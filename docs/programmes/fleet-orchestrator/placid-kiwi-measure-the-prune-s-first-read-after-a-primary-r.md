+++
type = "task"
mode = "afk"
status = "closed"
repos = ["relais-fabric", "homelab"]
blocked_by = ["grim-cork-release-relais-fabric-with-the-batched-prune-and"]
+++
# Measure the prune's first read after a primary restart on the homelab

## Question

On the homelab, after the batched prune is released and pinned (grim-cork),
time the prune's first read after a `relais-primary` restart, when the cache
is cold, against the 1 s statement limit. Locally the cold read's 1 MB size
check took 918 ms under EXPLAIN (ample-crate), close to the limit. Does the
first read on the homelab stay under 1 s?

## Look at

- ample-crate's Resolution, "Limits" and the cold-table note.
- The primary's log for the `57014` line and the prune's log line
  (`a full audit batch, its records kept for a later read past 1 MB`).

## Answer looks like

A recorded time for the first read after a restart on the homelab, with the
restart's time and the primary log line, and a verdict: under 1 s, or a
`57014` that says lower `BATCH_TICKETS` or `BATCH_AUDIT` in `prune.rs` and
release relais-fabric.

## Resolution

gist: under 1 s. On the homelab, the first `fleet_rows` read after a restart took 83 ms with no `57014`. The prune's 1 MB size statement takes 0.46 ms there.

- **What ran.** `relais-primary` ran image `main-b3ab625` (relais-fabric #37,
  after the batched prune `899d34f`), pod `relais-primary-9455b5f4f-52hfm`.
  The `primary` container last restarted at 2026-12-28T23:27:19Z. It waited
  for the schema lock and printed `protocol 1 on 0.0.0.0:8080` at 23:27:52.
  The `primary-operator` container started at 23:03:02 (`protocol 1 on
  0.0.0.0:8081`).
- **The first read.** Since that restart, nothing had called `fleet_rows`.
  The audit holds two such reads ever, the earlier one on 2026-12-27. At
  2026-12-29T00:02:42Z, a read went from the Mac through the operator door,
  where the prune runs: `fleet_rows` for `fredericrous:homelab/agents-many-nodes`.
  It answered 200 in 83 ms in total, with 51 ms after TLS (curl `ttfb`
  0.083 s, `appconnect` 0.032 s). The audit row says `read`.
- **The log.** Neither container printed a prune line after that read:
  no `pruned`, no `57014`, no `prune … failed`. This is expected, because
  the live tables are small: `fleet_row` has 0 rows, `lease` 18, `audit` 283
  (176 kB). The prune stops at its first query, which finds nothing to drop.
- **The size statement itself.** The prune's first query and its 1 MB
  running total, run under `EXPLAIN (ANALYZE, BUFFERS)` on the primary
  instance `postgres-apps-3`, inside a transaction with
  `statement_timeout = '1s'`, for the same programme, then rolled back. The
  first query took 0.23 ms. The size scan took 0.46 ms, reading 14 rows
  through `lease_pkey` and `audit_resource`. That is 0.05 % of the limit,
  against the 918 ms of the local cold read over 2,000,000 audit rows.
- **Verdict.** Under 1 s. `BATCH_TICKETS` and `BATCH_AUDIT` stay as they
  are. A restart of the primary does not empty Postgres's buffers, so a
  colder read would need Postgres itself restarted. At these table sizes that
  read would still need only a few pages.
