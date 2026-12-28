---
status: done
branch: prog/fleet-orchestrator/ample-crate-the-prune-deletes-in-bounded-batches-when-a-back
repos: [relais, relais-fabric]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/ample-crate-the-prune-deletes-in-bounded-batches-when-a-back
plan-id: p-01MAX4PN1BJQQWYTWQVZBMQSJ4
---
# Prune in bounded batches

## Review panel
👉 **Decide:** none — approve if one read deleting at most 100 tickets and 5,000 audit rows is enough.
**Changed by review:** the probe keeps `audit_resource`'s order; the test slows deletes by a trigger, not by size; records per read asserted.
📍 relais, relais-fabric · 3 phases · 1128 words · next: Phase 2: commit the batch in relais-fabric. Panel: backend, lang:rust, tui, unix.
**Verdicts:** 4 approve; 2 carried; words 771 → 1128 (×1.46).
📄 Full reviews: [reviews](2026-12-28-prune-in-bounded-batches.reviews.md)

## Picture

```
 fleet_rows(repo, slug)  -- one transaction, each statement stops at 1 s
        |
 any ticket droppable?                       -- no --> answer
        |
 running total of rows + audit passes 1 MB?  -- no --> answer
   (stops at the first row past 1 MB)
        |
 take up to 100 droppable tickets (SKIP LOCKED)
        |
 delete up to 5,000 of their older audit rows
        |
 fewer than 5,000?  -- yes --> delete those tickets' records too
        |                no --> records stay: the next read finds them again
        v
 one `prune` audit row, commit, answer
```

Each read drops one bounded batch, so a backlog that no single 1 s statement
could delete shrinks read by read instead of rolling back every time.

## Goal

dark-cliff's prune deletes every droppable record and all their older audit in
one statement under a 1 s `statement_timeout`. A backlog too large for 1 s
rolls back on every read and never shrinks. Make each read delete a bounded
batch, so successive reads shrink the programme below 1 MB and no read fails.

## Non-goals

- A background job, a setting for the batch sizes, or more than one batch per
  read: the read stays one transaction, as it is.
- Pruning audit rows that name no ticket, or lease rows (dark-cliff's limits
  stand).
- Releasing relais-fabric or pinning homelab: the next fabric release carries
  it (filed as a leftover).

## Code review

- relais: none — markdown only
- relais-fabric: backend, lang:rust (unix, tui left out: no command line; architect left out: one private module behind an existing call)

## Phases

- [x] Phase 1 (relais): this plan
  (`docs/plans/2026-12-28-prune-in-bounded-batches.md`).
- [x] Phase 2 (relais-fabric): `crates/primary/src/prune.rs` and
  `crates/primary/tests/prune.rs`, as under Behaviour.
- [x] Phase 3 (relais): the Resolution in
  `docs/programmes/fleet-orchestrator/ample-crate-the-prune-deletes-in-bounded-batches-when-a-back.md`.

## Behaviour

In `crates/primary/src/prune.rs`:

1. **The 1 MB test stops early.** The three sums become one running total
   (`sum(n) OVER (ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)`) with
   `WHERE total > 1000000 LIMIT 1`, so the scan ends at the first row past the
   limit. Its audit branch probes `audit` once per distinct lease resource of the
   programme (`CROSS JOIN LATERAL (… OFFSET 0)`), so the `audit_resource` index
   serves it, instead of `resource IN (…)`,
   which seq-scanned the whole table, dead rows included.
2. **A batch of tickets.** The droppable select gets
   `ORDER BY l.resource LIMIT 100` before `FOR UPDATE OF l, f SKIP LOCKED`.
3. **A batch of audit.** The newest row of each batch resource is a backward
   probe of the index (`a.resource >= n.resource AND a.resource <= n.resource
   ORDER BY a.resource DESC, a.id DESC LIMIT 1`; with `=` the planner drops `resource`
   from the order and may walk the primary key past every newer row), not a `max` over all its
   rows; the older rows are chosen with `LIMIT 5000` and deleted by
   `id = ANY(ARRAY(…))`, so the delete walks the primary key, not the table.
4. **Records last.** The batch's records are deleted only when the audit
   delete took fewer than 5,000 rows, that is when no older audit of the batch
   is left. Otherwise they stay droppable and the next read takes them up
   again. A record never goes before its audit, so no audit is orphaned past
   the prune's reach.

The prune audit row, the failure line and the rollback stay as they are. The success line of a full audit batch (5,000 rows, records kept) ends with `; more older audit left, the next read goes on`, so a run of `0 records` lines does not read as a stuck prune.

`crates/primary/tests/prune.rs`: a test
`a_backlog_past_one_statement_shrinks_read_by_read` on a real Postgres:
200 droppable tickets with 500 older audit rows each (about 3.5 MB), and a
`AFTER DELETE ON audit REFERENCING OLD TABLE AS gone FOR EACH STATEMENT`
trigger that runs `pg_sleep(0.00002 * (SELECT count(*) FROM gone))` once (a
per-row sleep would round up to 1 ms a row), so the one-statement delete takes
at least 2 s on any host and a 5,000-row batch sleeps 0.1 s. It
first shows the premise: main's one-statement delete of that backlog, under
`statement_timeout = '1s'`, fails with `57014`. Then it reads until the
programme is under 1 MB: every read's prune commits (one more `prune` row per
read, counted through the index), no read drops more than 100 records and
at least one drops exactly 100, and the read that prunes nothing finds the
programme under 1 MB. The existing 13 prune tests pass unchanged.

## Stock option

None. Postgres has no batched retention of its own; a `pg_cron` job would hold
the `DONE` and shared-resource conditions outside the code that writes the
rows. The batch is three `LIMIT`s in the existing prune.

## Verification

| Check | Input | Expected |
|---|---|---|
| new test, batched prune | `cargo test -p relais-primary --test prune a_backlog` | exit 0, `1 passed` (a filter matching nothing also exits 0); more than 10 reads |
| new test, cost | 5 runs of the prune suite under the gate's load | slowest run of the new test recorded here, within the gate's time limit |
| new test, main's prune | in a throwaway worktree of the Phase 2 commit (`git worktree add --detach <tmp> <commit>`): `git -C <tmp> restore --source=origin/main -- crates/primary/src/prune.rs`, then in `<tmp>` `cargo test -p relais-primary --test prune a_backlog` | exit 101, `read 1 rolled back`, stderr names 57014 |
| query plans, once | `EXPLAIN (ANALYZE, BUFFERS)` of the size scan, probe and delete on the backlog followed by 1,000,000 newer rows of other resources | probe and size scan use `audit_resource`; each statement under 1 s |
| early stop | the 1,000 x 1,000 backlog, once by hand, with only the three-sum 1 MB query restored | read 1 rolls back on 57014; if it passes, the Decision log says the early stop has no guard |
| prune suite | `cargo test -p relais-primary --test prune` | 14 passed |
| gate | the commit gate of relais-fabric | passes |

## Decision log

- 2026-12-28: batch sizes 100 tickets and 5,000 audit rows, measured on the
  test backlog: a read's statements took 100 to 250 ms with 10,000 audit
  rows and the old outer hash join removed; 5,000 halves the delete for
  margin under 1 s on a loaded host. A `57014` failure line that repeats for one programme means a batch still passes 1 s and will be picked again: lower `BATCH_TICKETS` or `BATCH_AUDIT` in `prune.rs` and release fabric. decided-by: agent (ADR-0080).
- 2026-12-28: round 1 grew the body ×1.36 (797 → 1,084 words), past ×1.25: each
  addition is a verification guard or the one high finding (the index the probe
  walks). Taken, decided-by: agent (ADR-0080).

- 2026-12-28: the `newest` CTE is `MATERIALIZED`. Inlined, its probe ran once
  for every audit row: with no statistics, 1,104 rows of one ticket took 977 ms
  and `audit_alone_past_1_mb_is_pruned` timed out in the full suite. Found while
  implementing. decided-by: agent (ADR-0080).
- 2026-12-28: the committed test's backlog (200 x 500) is too small to catch
  the early stop's removal; the hand check below is its guard, and showed that
  it is needed.

- 2026-12-28: the full-batch log line reads `; a full audit batch, its records
  kept for a later read past 1 MB`, not the planned `; more older audit left, the
  next read goes on`: every code-review seat found the planned one could promise
  a read that never comes (exactly 5,000 rows left, or the batch took the
  programme under 1 MB). `Pruned::records` is `None` for that case.

## Verification results

All on 2026-12-28, at load 9 to 17. The SQL checks ran on `f0b26f493`; the
review fix `b932e41ea` changed only the log line and its unit test, and the
suite, the unit test and the gate were run again on it.

| Check | Observed |
|---|---|
| new test, batched prune | exit 0, `1 passed`, more than 10 reads (asserted), at least one read dropped exactly 100 records |
| new test, cost | 5 runs of the prune suite: `14 passed` each, 10.8 to 14.9 s per run; the whole suite bounds the new test, far inside the gate's 8 min idle and 1 h total limits |
| new test, main's prune | throwaway worktree, main's `prune.rs`: exit 101, `read 1 rolled back after 1.43s: 3355991 bytes`; the 57014 line is in libtest's captured output on stdout, not on stderr (0 lines there) |
| query plans, once | 1,000 x 1,000 backlog plus 1,000,000 newer rows of 1,000 other resources: the probe is an `Index Scan Backward using audit_resource`, the size scan an `Index Scan using audit_resource` per resource, the delete `audit_pkey`; 6 reads of 115 to 147 ms each (size scan 77 to 94 ms), 124 to 176 ms after `ANALYZE`; the first read after the insert, on a cold table: its size scan's EXPLAIN took 918 ms, and that read committed (`prunes=1`) |
| early stop | same backlog, without the newer rows, three-sum restored: all 6 reads fail on 57014, `prunes=0`. The early stop is needed |
| prune suite | on `b932e41ea`: `14 passed` in 9.25 s, and the unit test `a_full_audit_batch_says_its_records_wait_for_a_later_read` passes (`--lib`) |
| gate | the relais-fabric commit gate passed on `f0b26f493` and on `b932e41ea` (26 checks each) |

## Implementation review

- implementation-review (opus): approve-with-changes, then Delta approve-with-changes; the log line fixed, the plan text fixed here (gate limits, results on `b932e41ea`); deliberate: the reviewed Behaviour keeps the planned wording, the Decision log states the new line. 51k + 32k, 67 s + 31 s.
- backend (sonnet): approve-with-changes, then Delta approve; the log line fixed; stale statistics checked by hand (the `older` select is a bitmap scan of `audit_resource`). 34k + 17k, 51 s + 7 s.
- lang:rust (sonnet): approve-with-changes, then Delta approve; `Pruned::records` became `Option<u64>`, decided once. 29k + 13k, 26 s + 5 s.
- implementation-review, relais tree (opus): approve-with-changes, then Delta approve-with-changes; the Resolution's cold read, batch wording and read bound fixed; the plan's cold-read row made exact here. 82k + 89k, 27 s + 15 s.

<!-- panel: repos=relais,relais-fabric adds= reviewers=backend,lang:rust,tui,unix body-sha=276ecdcbfe02 -->
