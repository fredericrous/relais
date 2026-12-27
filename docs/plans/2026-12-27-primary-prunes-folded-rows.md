---
status: done
branch: prog/fleet-orchestrator/dark-cliff-the-primary-prunes-fleet-rows-and-audit-past-1-m
repos: [relais, relais-fabric, homelab]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/dark-cliff-the-primary-prunes-fleet-rows-and-audit-past-1-m
plan-id: p-01MAVGNCDKG3WS4ENC96Y8JZ85
---
# Primary prunes folded rows

## Review panel
👉 **Decide:** none — approve if a folded `DONE` record and its older audit may go after a day.
📍 relais, relais-fabric, homelab · 4 phases · 1510 words · next: Phase 1. Panel: backend, lang:rust, platform, tui, unix, architect, po (sonnet-5-6), codex.
**Changed by review:** a 1 s limit per prune statement; audit of events, seats and intents kept; both log lines specified.
**Verdicts:** 7 approve-with-changes, codex approve-with-changes (2 high, applied); 11 carried; words 1088 → 1510 (×1.39).
📄 Full reviews: [reviews](2026-12-27-primary-prunes-folded-rows.reviews.md)

## Picture

```
 tick: fleet_rows(repo, slug)
        |
        v
 any ticket folded DONE a day ago, no live lease?   -- no --> answer
        | yes
 rows + their audit past 1 MB?                     -- no --> answer
        | yes
        v
 one transaction                      kept
   delete those fleet_row records     every lease row (all resume reads)
   delete the audit behind them       the newest audit row of each
        |                             every other record and its audit
        v
      answer
```

A read of a large programme first drops what its finished tickets left, and
never the lease row that `resume` judges by.

## Goal

The primary keeps every fleet record and every audit row for ever. Once one
programme's rows and their audit pass 1 MB, it drops the records of tickets
folded more than a day ago and the audit behind them. A live lease, an open
ticket's record and every answer of `resume` stay as they were.

## Non-goals

- Audit rows that name no ticket or event: a programme's reads (`fleet_rows`),
  the holder sweeps, seats, refusals. They are filed as a leftover.
- Deleting lease rows: they carry the epoch and the tenure that fence a holder.
- A setting for the size or the age, or a background job.
- Writing `folded`: no released tick writes it yet (steep-quail). Until then the
  prune finds nothing.

## Code review

- relais: none — markdown only
- relais-fabric: backend, lang:rust (unix, tui left out: no command line; architect left out: one private module behind an existing call)
- homelab: platform (backend, architect left out: an image pin)

## Behaviour

- **When.** `fleet_rows` is the call whose answer grows, only operators may send
  it, and each drive pass sends it. Before it answers, the primary looks for a
  record it may drop, then measures the programme, and prunes only past
  1,000,000 bytes. The size is the text length of the programme's lease rows,
  fleet records and the audit rows naming one of those resources. A programme
  nobody reads is not pruned: nothing grows there either.
- **What may go.** A ticket's record whose state is `folded` since at least
  86,400 s, by the primary's clock, whose report's first word is `DONE`, and whose
  lease is released or lapsed. The primary cannot read a map, so a folded `DONE`
  stands for "closed"; anything else may be an open ticket's and stays. The day
  lets a peer with an old copy of the map see the fold before the record goes.
  All such records of the programme go at once.
- **An event's record stays.** Its `folded` is the only mark that the event was
  judged; without it a tick would fold the same event again.
- **Audit.** For each dropped record, the audit rows naming its resource with a
  lease's or a record's op (`acquire`, `renew`, `release`, `resume`,
  `write_fleet_row`), but the newest; only those are measured too. An audit row does
  not say its kind, so a resource that an event or a seat also has a lease on, live
  or not, keeps all its audit.
- **`resume`** reads the lease row alone, and that row is not touched: the epoch
  keeps rising, a stale epoch stays refused, a lapsed hold nobody took is still
  resumed.
- **What a tick sees.** The dropped ticket is still in the answer, with
  `written: None`, as a row claimed and not written. `docs/shared-state.md` says
  so, for steep-quail, which will read `folded`.
- **Two containers** serve one database. The prune locks each lease and record it
  drops (`FOR UPDATE … SKIP LOCKED`, which judges a changed row again) in the
  order a write takes them. A lease another transaction holds is left for a later
  read, so the prune never waits on a claim. Each container serves one request at
  a time, so each statement of the prune has 1 s (`SET LOCAL statement_timeout`);
  past it the prune fails as below, and the read runs without that limit.
- **A failed prune** (the look for a record, the measure or the delete) is its own
  transaction: it rolls back, the read is answered, and stderr gets one line,
  `relais-primary: prune <repo>/<slug> failed: <SQLSTATE> <server message>; nothing dropped, the next read retries`
  (the error's own `Display` says only `db error`).
- **A trace.** A prune that drops at least one record (one that skips every locked
  record writes nothing) writes one audit row (op `prune`, resource
  `<repo>/<slug>`, outcome `pruned`) and one stderr line,
  `relais-primary: pruned <repo>/<slug>: <n> records, <m> audit rows`.
- **Schema.** `0008_audit_resource.sql` adds an index on `audit (resource, id)`,
  under an advisory lock since two containers start at once. It runs
  `CREATE INDEX` only when the index is absent, so a later boot takes no lock on
  `audit`. The first build blocks audit inserts until it ends: the live table had
  140 rows on 2026-12-27, so that is accepted.

## Phases

- [x] Phase 1 (relais): this plan
  (`docs/plans/2026-12-27-primary-prunes-folded-rows.md`) and the rule in
  `docs/shared-state.md`.
- [x] Phase 2 (relais-fabric): `crates/primary/src/prune.rs`, its call in
  `crates/primary/src/fleet.rs`, `crates/primary/src/lib.rs`,
  `crates/primary/schema/0008_audit_resource.sql`,
  `crates/primary/tests/prune.rs`, `README.md`, and `FABRIC_N` (4 → 5, which
  releases `v0.124.0+fabric.5`).
- [x] Phase 3 (homelab): both containers of
  `kubernetes/homelab/apps/relais-primary/deployment.yaml` pinned to phase 2's
  digest; merged, reconciled, checked live. The manifest pins `+fabric.3`, so the
  image also carries `+fabric.4` (an-t152: actor tokens, off until its variables
  are set, and the table `principal_grant`) unless an-t152 has rolled it out by
  then; the PR says which, and what a revert undoes.
- [x] Phase 4 (relais): the Resolution in
  `docs/programmes/fleet-orchestrator/dark-cliff-the-primary-prunes-fleet-rows-and-audit-past-1-m.md`.

## Verification

- Phase 2: `cargo test -p relais-primary --test prune` on a real Postgres:
  - a programme past 1 MB holds folded `DONE` tickets, a folded one under a live
    lease, a folded `HELD` one, a running and a held one with lapsed leases, a
    folded event, and one folded an hour ago →
    after a read it measures under 1 MB, only the old folded records are gone,
    each dropped resource has one audit row, its newest, and the rows of
    another programme, one nested under this one (`<repo>/<slug>/x/t`)
    included, are unchanged (the prune takes direct children only, as
    `programme_rows` does);
  - the same calls on a second database that is never read → every `resume` tried
    (current epoch, earlier epoch, former holder, released, lapsed) gives the
    same answer on both;
  - under 1 MB → nothing is dropped;
  - audit alone past 1 MB → pruned;
  - a lease locked by another connection → its record is kept, the read
    answers without waiting, and with nothing else to drop no `prune` audit row
    is written;
  - a ticket sharing its resource with an event, a seat or an intent → their audit
    is kept;
  - a delete slowed past 1 s → the prune rolls back, the read answers, and a
    renewal after it succeeds;
  - a prune that fails (a trigger the test installs, raising on `DELETE` from
    `audit`) → the read still answers and no record is gone;
  - a prune that drops records leaves one audit row (op `prune`, resource
    `<repo>/<slug>`, outcome `pruned`), and a read that drops none leaves none;
  - a store over an older database, then a second one → the index is there.
- Phase 2: `scripts/conformance.sh <scratch-dir>` (relais's suite against the primary; the
  directory must not exist) passes.
- Phase 3: the live `audit` count is taken again before the merge (under 100,000
  rows, else the index build is timed on a copy first). `kustomize build` renders; both containers run the new digest, Ready,
  0 restarts after 10 minutes; the index exists; the counts of `lease` and
  `fleet_row` are not lower than before; after one `fleet_rows` read sent through
  the operator door with the Mac's certificate (no node drives through the primary
  yet), the read is answered, `audit` has its row with outcome `read`, and
  neither container's stderr has a prune failure line.

## Rollback

Revert the homelab commit. The previous image ignores the index. Dropped records
do not come back. A record with a session bars other nodes from starting its ticket
(`launched_elsewhere`), whatever its state: once it is dropped, a node whose map is
more than a day old can start that DONE ticket again. This risk is accepted.

## Decision log

- 2026-12-27: keep every lease row, drop only records and audit. Deleting the
  lease would restart its epoch at 1, and an old token could then match a new
  tenure. Cost: about 250 bytes a closed ticket, so 1 MB is about 4,000 of them.
  decided-by: agent (ADR-0080).
- 2026-12-27: prune on the read, not at a write or on a timer. A task may write
  its own row and must not cause deletions; a timer needs a thread and a second
  connection. decided-by: agent (ADR-0080).
- 2026-12-27: all droppable records go, not the oldest until under the limit. 1 MB
  is a trigger, not a bound: lease rows, newest audit rows and event records stay, and
  once they pass it alone each read that finds an eligible record prunes it. decided-by: agent (ADR-0080).

- 2026-12-27: the index `audit_resource` is partial (`octet_length(resource) <= 1000`)
  and the prune keeps the audit of longer names: a btree refuses a long value, so a
  full index would have refused the audit insert itself. Found by the implementation
  review; it narrows what the Behaviour says about audit. decided-by: agent (ADR-0080).
- 2026-12-27: an-t152 rolled out `+fabric.4` first (homelab #2599), so homelab #2602
  carries `+fabric.5` alone and a revert returns to `main-1e302c6`.
- 2026-12-27: the decisions pack was one commit behind in relais and in homelab; its
  refresh rides both branches (`guidance.generated-block-rides-the-change`).

## Stock option

None. Postgres has no size-triggered retention: partitions drop whole ranges of time,
which would take a live ticket's rows, and a scheduled SQL job (`pg_cron`) would hold
the `DONE` and shared-resource conditions outside the code that writes the rows, and
needs an extension. The prune is one file, called where the size matters.

## Verification results

Observed on 2026-12-27.

| input | expected | actual |
|---|---|---|
| `cargo test -p relais-primary --test prune`, real Postgres | every case above | 13 passed |
| `scripts/conformance.sh` | every suite passes | exit 0; green in CI on relais-fabric #25 and on its main |
| 18 mutations of the prune and its index | each fails a test | 16 do; 2 change no result, because another condition repeats the check |
| 100 records and 100,200 audit rows | under 1 s a statement | the whole prune in 350 ms |
| live counts before the merge | `audit` under 100,000 | `audit` 140, `lease` 2, `fleet_row` 0 |
| homelab #2602 reconciled | both containers on the new digest, 0 restarts after 10 min | both on `sha256:9fbfcae8…`, ready, 0 restarts at 11 min |
| the live index | present | `audit_resource`, partial |
| live counts after | `lease` and `fleet_row` not lower | `audit` 170, `lease` 3, `fleet_row` 0 |
| one `fleet_rows` read, operator door, the Mac's certificate | answered, audited as `read` | HTTP 200, audit row 250 `read` |
| both containers' stderr | no prune failure line | none |

No live prune has happened: the live primary holds no fleet row yet, so the drop itself
is proven on the test Postgres only. The read was sent with the address pinned
(`curl --resolve`): the Mac's system resolver does not find the name, `dig` does.

## Implementation review

- relais: approve after a delta; 4 findings fixed (146k tokens, 77 s). `deliberate: wording, after the Delta`: shared-state names an event or a seat, not an intent.
- relais-fabric: approve after its deltas; backend and lang:rust approve. `deliberate: wording`: one test comment.
- homelab: approve-with-changes, 3 findings in the plan text, fixed; platform approve (132k tokens, 61 s).

<!-- panel: repos=relais,relais-fabric,homelab adds=contract reviewers=architect,backend,lang:rust,platform,po,tui,unix body-sha=0169e288e552 -->
