---
status: done
branch: prog/fleet-orchestrator/square-torch-the-primary-keeps-a-retention-rule-for-audit-row
repos: [relais, relais-fabric]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/square-torch-the-primary-keeps-a-retention-rule-for-audit-row
plan-id: p-01MAYDQWSMY39AYK85Y3SVSFE5
---
# Ticketless audit expires

## Review panel
👉 **Decide:** none — approve if ticketless audit may go after 7 days, the newest of each kind kept.
**Changed by review:** the slice shrinks after a timeout; a halved slice does not end the pass; no look during a drain.
📍 relais, relais-fabric · 3 phases · 1378 words · next: Phase 2: write expire.rs in relais-fabric. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Verdicts:** 2 approve, 2 approve-with-changes (applied), codex 3 (settled); 3 carried; words 1109 → 1378 (×1.24).
📄 Full reviews: [reviews](2026-12-28-ticketless-audit-expires.reviews.md)

## Picture

```
 worker loop: serve a request, ping, then
        |
 next look due?                    -- no --> wait for the next request
        | yes
 read the next 5,000 audit rows by id
        |
 delete those that are            keep
   older than 7 days                the newest of each (op, outcome)
   and name no ticket or event      lease audit of a ticket or an event
        |
 full slice, its last row older than 7 days?
        |  yes --> go on from it in 1 s
        |  no  --> pass over: log the count, start again in 1 h
```

A slow walk along the primary key drops old audit that no ticket owns, a
bounded slice at a time, after the reply has left.

## Goal

The primary writes one audit row for every call, and nothing removes those that
name no ticket: reads, node beats, day spend, seats, refusals. Two ticks over
about 34 maps would add about 100,000 rows a day. Drop them after 7 days, and
keep what a reader needs.

## Non-goals

- The lease audit of tickets and events. dark-cliff's prune drops that of folded
  tickets in programmes past 1 MB; the rest, event audit included, stays.
- Any table but `audit`. The kill switch and the ceiling (`fleet_control`), spend
  (`fleet_spend`, `task_spend`) and `resume` (`lease`) never read `audit`.
- A setting for the age, or a second age per op.
- Rolling the image out: the next fabric release and homelab pin carry it.

## Code review

- relais: none — markdown only
- relais-fabric: backend, lang:rust (unix, tui left out: no command line)

## Behaviour

- **What goes.** An audit row whose `at` is more than 604,800 s before the
  primary's clock, unless one of the two rules below keeps it.
- **The newest of each kind stays**, whatever its age: for each pair
  (`op`, `outcome`), the row with the highest `id`. So the last `swapped` of the
  kill switch, the last beat and the last refusal of each sort can always be read.
  The pairs are fixed words in the code, so what stays is bounded. "Newest per
  resource" would not be: day spend, settles and decisions name a new resource
  each time. dark-cliff's prune keeps its own rule: it may drop the newest row of a lease
  op when a folded ticket owns it; `lease` holds what readers need of those.
- **A ticket's or an event's audit stays**: a row with a lease op (`acquire`,
  `renew`, `release`, `resume`, `write_fleet_row`) whose resource has a `lease`
  row of kind `ticket` or `event`. A seat that shares that name keeps its audit too.
  A holder's sweep (`renew_tickets`, `release_tickets`) names no ticket, so it goes.
- **When.** The worker looks after it has answered and pinged, never inside a
  request, not while its connection is known dead, and not once a drain has started.
  A look runs between `health.enter` and `health.leave`, as the ping does. It reads the
  next 5,000 rows by `id` and deletes among them in one transaction, each statement
  bounded to 1 s as in `prune.rs`. The place reached is kept in memory. If it read as many
  rows as it asked for and the last is older than 7 days, the next look is due 1 s later: the
  worker takes it on its next turn, at most 5 s away (its ping), so 1,000 rows a second
  or more. Otherwise the pass is over and the next starts from the first row 1 h later.
  The first pass starts with the process.
- **Two containers** share the database and each walks it. Deleting a row the other
  has deleted is a no-op, and neither can delete the newest of a kind.
- **Log.** On stderr. A pass that dropped rows prints
  `relais-primary: expired <n> audit rows older than 7 days`, `<n>` counting the whole
  pass; one that dropped none prints nothing, and no audit row is written. A look that
  fails prints
  `relais-primary: audit expiry failed: <SQLSTATE> <message>; nothing dropped, retried in 1 h`,
  or, with no server answer (the commit may have landed),
  `relais-primary: audit expiry failed: <error>: <source>; retried in 1 h`. The worker
  then pings, and the walk goes on an hour later from the same place. After a timeout
  (57014) it asks for half as many rows, down to 1, and keeps that size until the pass ends.
- **Schema.** `0012_audit_kind.sql` adds an index on `audit (op, outcome, id)`,
  behind an advisory lock and a catalog check as `0008` does. Without it, finding
  the newest of a rare kind reads every newer row. The probe runs once per pair of the
  slice, in the range form `prune.rs` uses, so `audit_pkey` cannot serve it. The live table had about 240 rows on
  2026-12-28, so the build is instant. The previous image ignores the index.

## Phases

- [x] Phase 1 (relais): this plan
  (`docs/plans/2026-12-28-ticketless-audit-expires.md`) and the rule in
  `docs/shared-state.md`.
- [x] Phase 2 (relais-fabric): `crates/primary/src/expire.rs`, its call in
  `crates/primary/src/health.rs`, `crates/primary/src/lib.rs`,
  `crates/primary/schema/0012_audit_kind.sql`, `crates/primary/tests/expire.rs`,
  `crates/primary/tests/health.rs`, and `README.md` ("Pruning" says today that such
  rows are not pruned).
- [x] Phase 3 (relais): the Resolution in
  `docs/programmes/fleet-orchestrator/square-torch-the-primary-keeps-a-retention-rule-for-audit-row.md`.

## Stock option

None. `pg_cron` needs an extension on the shared cluster and would hold the ticket
rule outside the code that writes the rows. Partitions by time would drop the
newest of a rare kind and a live ticket's audit.

## Verification

On a real Postgres, `cargo test -p relais-primary --test expire`, through one public
`Store` method that makes a look if one is due and returns the line to print:

| Input | Expected |
|---|---|
| one call of each ticketless sort twice (reads, beat, day spend, seat, refusal, control swap), a ticket's and an event's lease calls, then 7 days and 1 s | the older of each pair is gone, the newer stays; ticket and event rows are untouched |
| a row exactly 7 days old, and one 1 s older, both superseded | the first stays, the second goes |
| the same calls on two databases, one expired | every `resume`, `fleet_control`, `fleet_day_spend`, `fleet_nodes`, `fleet_rows` and `holds` answers the same, and so does a budgeted `reserve` |
| 12,000 old rows of one kind behind 6,000 old rows of a ticket | at most 5,000 go per look; the newest one is left; the ticket's 6,000 stay |
| a kept newest row that a newer one supersedes | it goes in the next pass, not before the hour |
| a trigger that raises on `DELETE` | nothing is gone, the failure line, the next call is served, no second try before the hour; the walk then resumes and prints one line whose count is the rows dropped |
| 6,000 old superseded rows, a `DELETE` trigger that times out above 2,500 rows | the next look, an hour later, commits; the one after is due 1 s later, not 1 h, and all go in this pass |
| a store over an older database, then a second start during an open audit insert | the index exists, the second start does not wait |
| `tests/health.rs`: a worker step with an old superseded row; the same while draining | the row is gone after the step; it stays |

Also: `cargo test -p relais-primary --test prune` passes unchanged; once by hand,
`EXPLAIN (ANALYZE)` of a look over 1,000,000 newer rows uses `audit_kind` and
`audit_pkey` and stays under 1 s, before and after `ANALYZE`; removing the
newest rule, the ticket rule or the age test each fails a test.

## Rollback

Revert the relais-fabric commit. Expired rows do not come back; no call reads them.

## Decision log

- 2026-12-28: 7 days, one age for all. At about 100,000 rows a day (an estimate:
  2 ticks a minute, about 35 calls each) that is under a million rows, about 150 MB
  before indexes; 30 days would be four times that on a shared cluster. Refusals are
  on stderr too. decided-by: agent (ADR-0080).
- 2026-12-28: a walk by `id` in the worker, not on a request. `fleet_rows` or
  `beat_node` would tie expiry to a node being up, while refusals and `holds` grow
  the table without one. decided-by: agent (ADR-0080).
- 2026-12-28: `prune.rs` hides `op` from the new index (`(a.op || '') = ANY($2)`), which
  the plan did not foresee: Postgres combined `audit_kind` with `audit_resource`, and
  `a_backlog_past_one_statement_shrinks_read_by_read` timed out at times. What the prune
  drops is unchanged. So phase 2 also touches `crates/primary/src/prune.rs`. decided-by: agent (ADR-0080).

## Verification results

Observed on 2026-12-28, first on relais-fabric rebased on `4d303ab`, then again on
`59c83c1` (famed-cup's schema lock, #32): `0012` runs before the lock is released.

| Check | Observed |
|---|---|
| `cargo test --workspace` | on both bases: exit 0; `expire` 8 passed, `prune` 14 passed, `health` 29 passed |
| fabric push gate on `6e1ffed` (`59c83c1`) | `pre-push-cargo-test` passed and stamped |
| the look over 1,000,000 newer rows (reported by the implementing worker) | `audit_kind` and `audit_pkey`, about 20 ms, before and after `ANALYZE` |
| newest rule, ticket rule, age test removed in turn (reported by the same worker) | each fails a test in `expire.rs` |

The implementing run `run-663b1d9fa4c29-b71` ended `budget_exhausted` while its suite was
compiling; the second run verified that same candidate.

## Implementation review

- relais-fabric, implementation-review (opus): approve-with-changes, then Delta approve; a flag argument and the suite run after the rebase fixed. 81k + 57k, 102 s + 52 s.
- relais-fabric, backend (sonnet): approve-with-changes, then Delta approve; tests of a failed look and of a dead connection added. 46k + 26k, 49 s + 22 s.
- relais-fabric, lang:rust (sonnet): approve-with-changes, then Delta approve; `LastRead` and `with_source`. 53k + 23k, 54 s + 11 s.
- relais-fabric after the rebase on `59c83c1` (tree `34c0575d`): implementation-review (opus) approve-with-changes, the base named here fixed; backend and lang:rust (sonnet) approve. Each checked that `0012` runs under the schema lock.
- relais (opus): approve-with-changes, then Delta approve-with-changes; the audit wording and the handoff fixed; its last finding, this missing record, is fixed here. 60k + 37k, 52 s + 28 s.

<!-- panel: repos=relais,relais-fabric adds= reviewers=backend,lang:rust,tui,unix body-sha=bbfc79251f75 -->
