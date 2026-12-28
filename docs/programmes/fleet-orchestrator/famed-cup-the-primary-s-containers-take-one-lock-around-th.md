+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais-fabric"]
+++
# The primary's containers take one lock around the migrations

## Question

Both relais-primary containers apply the schema at the same moment. In the
fabric.4 rollout `primary-operator` exited once with `schema: db error`, then
recovered (reported by an-t152); it did not recur in dark-cliff's rollout.
One lock (a Postgres advisory lock) around all the migrations would close it.

Filed by the fold of dark-cliff (its leftovers, 2026-12-27).

## Look at

- relais-fabric `crates/primary` migrations and their start-up path.

## Answer looks like

A test starting two primaries on one empty Postgres at once: both come up,
the schema is applied once, and neither exits.

## Resolution

gist: `Store::new` holds one Postgres advisory lock around all the migrations, so a second container starting at once waits instead of exiting with `schema: db error`.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/famed-cup-the-primary-s-containers-take-one-lock-around-th.md.

- **The cause.** `CREATE TABLE IF NOT EXISTS` races with itself: both containers
  find no table, and the second fails on a duplicate key in Postgres's catalog.
  Main's binary, started twice at once on an empty database, failed 40 times of 40.
- **The lock.** `pg_advisory_lock` on the key `schema`, taken before the first
  migration and given back after the last. It belongs to the session, not to one
  transaction around everything: that would hold the locks on `lease` and
  `principal_grant` together and could deadlock with a serving container.
- **What a wait looks like.** The later container prints `waiting for the schema
  lock`, then serves. relais-fabric's README has the query that names a stuck holder.
- **Proof.** `two_primaries_starting_at_once_apply_the_schema_once` in relais-fabric
  `crates/primary/tests/signals.rs`, on a real Postgres: both serve, neither exits,
  and every table, index and trigger is created once, by one session, under the lock.
  It fails without the lock and when the lock is given back early. The new binary
  served 40 double starts of 40.
- **Limits.** The wait has no deadline of its own: in homelab the liveness probe
  restarts the container after about 50 s. The session of a start killed while it
  waits leaves the server within seconds (8 s observed).
- **Live.** relais-fabric #32. Not released: the next relais-fabric release
  carries it.
- **Left to file.** The relais-fabric release that carries it and its homelab
  roll; and the line `schema: db error`, which names no cause.

Plan: [2026-12-28-one-lock-around-the-migrations](../../plans/2026-12-28-one-lock-around-the-migrations.md).
