---
status: active
branch: prog/fleet-orchestrator/famed-cup-the-primary-s-containers-take-one-lock-around-th
repos: [relais, relais-fabric]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/famed-cup-the-primary-s-containers-take-one-lock-around-th
plan-id: p-01MAYCWQAG93J3D8QSH5753NJA
---
# One lock around the migrations

## Review panel
👉 **Decide:** none — approve if a second container waiting for the first is the wanted start.
📍 relais, relais-fabric · 3 phases · 1004 words · next: Phase 2: the lock in relais-fabric. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt-6-astra).
**Changed by review:** a start that waits prints one line; the test proves the lock is held at each creation; the stuck-holder risk is recorded.
**Verdicts:** 3 approve-with-changes, 1 approve; 5 carried; words 817 → 1004 (×1.23). codex approve-with-changes, 2 carried.
📄 Full reviews: [reviews](2026-12-28-one-lock-around-the-migrations.reviews.md)

## Picture

```
 container primary              container primary-operator
        |                                |
 take the schema lock           take the schema lock ... waits
        |                                :
 0001, 0002, ... 0011                    :
        |                                :
 give the lock back  ------------------> has it
        |                                |
 listen, serve                  0001 ... 0011 (all there: no-ops)
                                         |
                                give the lock back, listen, serve
```

Whichever container comes second waits, then finds the schema already there.

## Goal

The two relais-primary containers of one pod start together and both apply the
schema. Migrations 0005, 0008 and 0010 take a lock each; the other eight take
none, and `CREATE TABLE IF NOT EXISTS` is not safe against itself: two at once
can both find no table, and the second then fails on a duplicate key in
Postgres's own catalog. The failed container prints `schema: db error` and
exits 2, as `primary-operator` did once in the fabric.4 rollout, which brought
the new table of 0007. Hold one lock around all the migrations, so the second
container waits instead of failing.

## Non-goals

- A table of applied migrations, or a migration tool: every migration stays
  repeatable and runs at every start.
- Removing the locks inside 0005, 0008 and 0010: tests apply those files on
  their own, and an image that predates this change takes only those.
- One transaction around all the migrations (see Decision log).
- A `FABRIC_N` bump, a release or a homelab roll: the next relais-fabric
  release carries it, as for ample-crate.

## Code review

- relais: none — markdown only
- relais-fabric: backend, lang:rust, tui (one new log line; unix left out: no change to a command or an exit status)

## Phases

- [x] Phase 1 (relais): this plan
  (`docs/plans/2026-12-28-one-lock-around-the-migrations.md`).
- [ ] Phase 2 (relais-fabric): `crates/primary/src/lib.rs`,
  `crates/primary/tests/signals.rs` and `README.md`, as under Behaviour.
- [ ] Phase 3 (relais): the Resolution in
  `docs/programmes/fleet-orchestrator/famed-cup-the-primary-s-containers-take-one-lock-around-th.md`.

## Behaviour

1. `Store::new` first tries
   `SELECT pg_try_advisory_lock(hashtextextended('schema', 0))`. When that is
   false it prints `relais-primary: waiting for the schema lock` to stderr and
   blocks on `pg_advisory_lock` of the same key. Then it runs the eleven
   migrations in today's order, each its own implicit transaction as today,
   then `SELECT pg_advisory_unlock(hashtextextended('schema', 0))`.
2. The lock belongs to the session, so when a migration fails, `Store::new`
   returns the error and drops the client, and Postgres frees the lock as the
   connection closes. The key `schema` is no key in use today: the others are
   `schema/<file>`, `<kind>/<resource>`, `intent/<id>`, `decision/<run>`,
   `spend/<holder>` and `fleet_control`.
3. A container that waits for the lock is not serving yet: it answers no
   probe, so the liveness probe (10 s, then 3 failures 20 s apart in homelab)
   restarts it after about 50 s, and SIGTERM ends it with 143.
4. `README.md`, under "Exit status", says that primaries starting together on
   one database take turns applying the schema, and quotes the waiting line with
   the way to find a stuck holder.

`crates/primary/tests/signals.rs`, which already runs the binary on a
throwaway Postgres, gains
`two_primaries_starting_at_once_apply_the_schema_once`:

- on an empty database, an event trigger on `ddl_command_end` records the
  backend pid and the object of every `CREATE TABLE`, `CREATE INDEX` and
  `CREATE TRIGGER` that created something, and whether that backend then holds
  the schema lock (its own granted row in `pg_locks`);
- the test holds the schema lock, starts two primaries, and waits until two
  sessions wait on an advisory lock; at that point no table of the primary
  exists, and each primary has printed the waiting line;
- it gives the lock back; both primaries print the `protocol` line and
  neither has exited;
- the recorded objects include `lease` and `task_spend`, no object is recorded twice, and
  all of them carry one backend pid and were created with the lock held.

`wait_until_blocked` takes the number of waiting sessions; its present caller
passes 1.

## Stock option

`pg_advisory_lock` is Postgres's own answer and the one migration tools
(sqlx, refinery's callers, golang-migrate) use. A migration tool would bring a
table of versions this schema does not need.

## Verification

| Check | Input | Expected |
|---|---|---|
| the failure is this race | main's binary, two at once on a fresh database, repeated by hand up to 200 times | at least one exits 2 with `schema: db error`, and Postgres's log names a duplicate key in the catalog |
| the fix closes it | the same loop with the new binary, 200 times | no exit, both serve every time |
| new test | `cargo test -p relais-primary --test signals two_primaries` | exit 0, `1 passed` |
| new test without the lock | the same, with the lock and unlock lines removed by hand | fails: two sessions never wait on the lock |
| new test, lock given back early | the same, with the unlock moved by hand above the first migration | fails: an object was created without the lock held |
| start-up time | from start to the `protocol` line for two at once, on a fresh and on an existing database | far below 50 s |
| the package | `cargo test --workspace` | exit 0 |
| conformance | `scripts/conformance.sh <new-scratch-dir>` (CI runs it again) | exit 0 |
| ticket | `relais programme check docs/programmes/fleet-orchestrator` | exit 0 |

## Decision log

- 2026-12-28: a session lock, not one transaction around everything. In one
  transaction the `ALTER TABLE lease` of 0003 would keep `lease` locked while
  0009 waits for `principal_grant`; a container already serving a grant
  registration holds `principal_grant` and waits for `lease`: a deadlock.
  Separate transactions keep today's short table locks. The service connects
  to Postgres directly (`postgres-apps-rw`), so no pooler can separate the
  lock from its session. decided-by: agent (ADR-0080).
- 2026-12-28: accepted risk of a session lock: if the holder's node vanishes
  between two migrations, its idle backend keeps the lock until Postgres drops
  the session, and new containers wait and restart until then. The remedy is to
  `pg_terminate_backend` the pid that holds the `advisory` row in `pg_locks`.

## Outcome

<!-- panel: repos=relais,relais-fabric adds= reviewers=backend,lang:rust,tui,unix body-sha=330cc1812c21 -->
