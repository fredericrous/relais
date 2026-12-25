---
status: done
branch: prog/fleet-orchestrator/svelte-flock-the-primary-holds-the-fleet-s-shared-rows
repos: [relais, relais-fabric, homelab]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/svelte-flock-the-primary-holds-the-fleet-s-shared-rows
plan-id: p-01MAJVG415MZ4EHVPZ5V54TH93
---
# Primary holds fleet rows

## Review panel
👉 **Decide:** none — approved by the programme's approval (ticket session).
📍 relais, relais-fabric, homelab · 5 phases · 1 release · next: Phase 1. Panel: backend, architect, lang:rust, platform, po, tui, unix (sonnet).
**Changed by review:** a trigger keeps the tenure true after a rollback; named locks; a tick never claims just to read.
**Verdicts:** 5 approve, 2 approve-with-changes; 3 carried; words 1420 → 1715 (×1.21). ⚠ codex: usage limit until 2026-12-26.
📄 Full reviews: [reviews](2026-12-24-primary-holds-fleet-rows.reviews.md)

## Picture

```
 laptop tick                 relais-primary                homelab tick
 -----------                 --------------                ------------
 claim_ticket  ----------->  lease (epoch, tenure)  <----  claim_ticket
 write_fleet_row --------->  fleet_row              <----  fleet_rows
 beat_node  -------------->  fleet_node             <----  fleet_nodes
 record_day_spend -------->  fleet_spend            <----  fleet_day_spend
 swap_fleet_control ------>  fleet_control          <----  fleet_control
```

Both ticks read and write the same five tables, and every row write is
fenced by the lease of the ticket it describes.

## Goal
The two ticks of ADR-0122 get the store they share: public relais names the
operations, `relais-fabric` serves them, and the deployed primary answers them.
No tick calls them yet, so one node behaves exactly as today.

## Non-goals
- Calling any of this from the tick (homey-quill, jade-grouse, steep-quail,
  icy-deer) and switching a node to `shared_state = "external"`.
- The per-dispatch spend counter (broad-poppy) and `holds()` in the client.
- Who may call the primary (homelab an-t151, an-t152): the new node-level
  calls are operator-only, like the ones that name no holder today. No ticket
  gives the homelab tick such an identity yet (an-t152 grants ticket actors,
  which are task principals): reported as a leftover.
- Pruning `fleet_row` and `audit`: a few hundred bytes a ticket; revisit when
  a programme's `fleet_rows` answer passes 1 MB.

## Code review
- relais: backend, lang:rust, architect (unix, tui left out: the only output change is the word `event` in `holders`)
- relais-fabric: backend, lang:rust (unix, tui left out: no command line; architect left out: it serves the contract relais decides)
- homelab: platform (backend, lang:rust, unix, tui, architect left out: one image pin in a manifest)

## Behaviour

**The row is attached to the lease, not a second lease.** Holder, epoch and
expiry of a fleet row are read from the ticket's existing lease; the rest is
one record written under that lease. The primary stores and fences; which
state may follow which is the tick's rule. A tick reads `fleet_rows` first,
claims only a row it means to start or fold, reads it again under its lease, and
gives the lease back if it changed. It never claims just to read: that ends the
previous holder's `resume`.

New in `SharedState`, all required methods (no default, so a client that lacks
one does not compile). `Shared<T>` is `NodeDecides | Shared(T)`; `LocalState`
answers `NodeDecides` to every one of them and keeps nothing.

| Method | Answer | Rule |
|---|---|---|
| `resume(&LeaseToken)` | `Shared<LeaseToken>` | below |
| `claim_event(&EventRequest)` | `TicketAnswer` | `claim_ticket`'s rule on `ResourceId::Event { repo_key, slug, key }`, 30 minutes; `release_ticket` gives it back, `resume` extends it, and `renew_tickets` and `release_tickets` leave it alone |
| `write_fleet_row(&LeaseToken, &FleetRecord)` | `Shared<()>` | replaces the record; a lease not current is `LeaseLost` and changes nothing; a seat or intent lease is `Refused` |
| `fleet_rows(repo_key, slug)` | `Shared<FleetRows>` | the programme's tickets and events that have a lease or a record, in byte order of the resource; a `/` in `slug`, `id` or `key` is `Refused` |
| `beat_node(&NodeBeat)` | `Shared<()>` | replaces the node's beat, stamped by the primary's clock |
| `fleet_nodes()` | `Shared<FleetNodes>` | every node's last beat |
| `record_day_spend(node, &UtcDay, MicroUsd)` | `Shared<MicroUsd>` | keeps the larger of stored and given, answers what is kept |
| `fleet_day_spend(&UtcDay)` | `Shared<Vec<NodeSpend>>` | one figure per node, sorted by node |
| `fleet_control()` | `Shared<FleetControl>` | revision 0 and all `None` when never written |
| `swap_fleet_control(expected: u64, &ControlSettings)` | `Shared<u64>` | writes when the revision still is `expected`, answers the next one; else `CasConflict` naming both |

- `FleetRecord { node, session: Option, launched: Tick | Hand, state: Running |
  Reported | Folding | Folded | Held, report: Option, attempts: u32,
  cluster_failed_on: Option<UtcDay> }`.
- `FleetRow { resource, holder: Option, epoch, expires_at: Option, record:
  Option<FleetRecord>, state_since: Option<i64> }`. `holder` is `None` once
  released, and stays named when merely lapsed (a takeover needs to see it).
  `record` is `None` for a ticket claimed and not yet written.
  A rearm needs no state of its own: claim, write `Running` with no session, no
  report and 0 attempts, release; a released `Running` row with no session is
  startable.
  `state_since` moves only when `state` changes.
- `FleetRows` and `FleetNodes` carry `now`, the primary's clock, so a tick
  judges 180 s and 10 minutes without trusting its own clock.
- `NodeBeat { node, free_seats: u32, repos: Vec<String> }`, read back with `at`.
- `ControlSettings { stop: Option<FleetStop>, ceiling: Option<MicroUsd>, lift:
  Option<FleetLift> }`: one row, so a trip judged on an old revision cannot
  overwrite a person's `start`. `FleetStop { source: Person | Ceiling, reason,
  at (RFC 3339), day, spend, ceiling }` and `FleetLift { day, spend, ceiling }`
  mirror `orchestrator::Stop` and `Lift`.
- `UtcDay` is built only by parsing `YYYY-MM-DD`; anything else is `Refused`.
- An unreachable primary is `Unreachable` on every call, reads included:
  nothing is answered from a cache.

**`resume`** extends a hold by its full TTL when the row's current holder is
the lease's holder, it is not released, and **no other holder** has had it
since the lease's epoch. It answers the row's current epoch. Same-holder
re-claims bump the epoch (a session runs `relais programme claim` at each
commit), so comparing epochs for equality would tell the tick that its own
live session had lost. Each lease therefore keeps `tenure_epoch`, the epoch at
which its holder last changed; `resume` accepts `tenure_epoch <= epoch <=
current`. A live hold is extended too. Taken over, taken over and released, or
released by its own holder: `LeaseLost`. A seat or intent is `Refused`.
`LeaseLost` from `write_fleet_row` may only mean such a re-claim: the caller
resumes and writes again, and only `resume`'s `LeaseLost` means the hold is lost.

`relais programme holders` prints the new hold kind as `event`, sorted after
`intent`, its key `<repo_key>/<slug>/<key>`. An older relais cannot decode it, so
the doc says every node runs v0.120.0 before the first `claim_event`.

**Two hosts, one key.** `claim::repo_key` hashes the checkout's local path, so
two hosts give one ticket two keys. The shared rows take any string; the doc
says the caller must pass a key that is equal on every node. Making it so is
homey-quill's, reported as a leftover.

relais-fabric: `Kind::Event`; ten wire operations under protocol version 1 (an
added operation is not a breaking change; an older primary answers
`malformed`). Those that carry a holder are admitted as leases are; the others
are operator-only. `resume`, `claim_event` and `write_fleet_row` fence and write
in one transaction under `acquire`'s advisory lock (`<kind>/<resource>`); the day
spend is one `GREATEST` upsert; the control swap has its own lock, so two first
writers cannot both win. A programme is matched with `starts_with`, never `LIKE`.

Migration `0005_fleet.sql` takes an advisory lock first (two containers start
together), widens the `lease.kind` check, adds a nullable `tenure_epoch`,
backfills only its NULLs, and creates `fleet_row`, `fleet_node`, `fleet_spend`
and `fleet_control`. A trigger on `lease` sets `tenure_epoch` to `epoch` on insert
and when `holder` changes, so the previous image keeps it true after a rollback.
The file runs at each start and must be repeatable. Rollback is that image: it
ignores the new tables, and rows of kind `event` stay unread.

## Phases
- [x] Phase 1 — the trait, both implementations, the checks and the doc:
  `crates/relais/src/shared_state/mod.rs`,
  `crates/relais/src/shared_state/types.rs`,
  `crates/relais/src/shared_state/fleet.rs`,
  `crates/relais/src/shared_state/local.rs`,
  `crates/relais/src/shared_state/fake.rs`,
  `crates/relais/src/shared_state/fake_fleet.rs`,
  `crates/relais/src/shared_state/conformance.rs`,
  `crates/relais/src/shared_state/conformance/fleet_rows.rs`,
  `crates/relais/src/cli/decide.rs`,
  `crates/relais/src/cli/programme/holders.rs`,
  `crates/relais/src/coordinator/seats/settle_queue.rs`,
  `docs/shared-state.md`, `features/work-programme-tickets.md`,
  `changes/fleet-rows.md`
- [x] Phase 2 — release relais v0.120.0, which the client pins:
  `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`
- [x] Phase 3 — relais-fabric serves them, pinned to v0.120.0 (closing the
  pull request `bump.yaml` may open for that tag):
  `crates/wire/src/lib.rs`, `crates/primary/src/lib.rs`,
  `crates/primary/src/families.rs`, `crates/primary/src/fleet.rs`,
  `crates/primary/schema/0005_fleet.sql`, `crates/primary/tests/fleet.rs`,
  `crates/client/src/lib.rs`, `crates/client/Cargo.toml`,
  `crates/client/tests/conformance.rs`, `Cargo.lock`, `RELAIS_VERSION`,
  `FABRIC_N`, `locks/v0.120.0.Cargo.lock`
- [x] Phase 4 — homelab pins the digest that merge built, in both containers
  (revert the pin at once when the pod is not Ready in 5 minutes: `Recreate`
  leaves no old pod):
  `kubernetes/homelab/apps/relais-primary/deployment.yaml`
- [x] Phase 5 — close the ticket and this plan in a docs pull request, once the
  rollout is observed:
  `docs/programmes/fleet-orchestrator/svelte-flock-the-primary-holds-the-fleet-s-shared-rows.md`

## Decision log
- 2026-12-24 — the row hangs on the existing ticket lease (decided-by: agent,
  ADR-0080): two leases on one ticket could disagree about who holds it.
- 2026-12-24 — transition rules stay out of the primary: a tick holds the lease
  while it reads the state, so there is no race for the primary to settle, and
  a rule change needs no rollout.
- 2026-12-24 — required methods, not refusing defaults: `holds()` had a default
  and the client still lacks it.
- 2026-12-25 — the release is v0.124.0: v0.120.0 to v0.123.0 shipped while the
  ticket was held. Read v0.124.0 wherever this plan says v0.120.0.
- 2026-12-25 — `FleetRow` is `{ resource, epoch, hold: Option<RowHold>, written:
  Option<WrittenRecord> }` (decided-by: agent, ADR-0080): the review found two
  pairs of `Option`s that always move together. `FleetStop.at` is unix seconds, not
  RFC 3339 text, so no reader parses it. `one_segment` is public for the client.
- 2026-12-25 — the review's fixes were made by hand, not through relais: small
  findings on a finished candidate, whose first run spent its wall clock queued.

## Verification
- Phase 1: `cargo test -p relais --features conformance fleet_rows` → runs more
  than zero tests, all pass on `FakeState`, and a test shows `LocalState`
  answers `NodeDecides` to all ten. The checks, each public and all run by
  `run_all_with_clock`, which the client already calls:
  a write is fenced and a refused one changes nothing; a released row keeps its
  record; `resume` after a lapse with no taker, after the holder's own
  re-claim, after a taker, after a taker who released, after a release; an
  event is held once and lapses; `state_since` moves only with the state; a
  programme's list leaves out a slug that merely starts the same; a beat is
  stamped by the primary; a day's spend never falls and days are apart; a
  stale control revision conflicts. A mutation (drop the `tenure_epoch` check)
  turns the resume check red. → 3 passed (the 19 checks run on `FakeState`; ten
  `NodeDecides`); with the check dropped, `resume_after_a_re_claim` panics: "an epoch
  from before the holder's tenure must be lease_lost".
- Phase 1: every method on a degraded `FakeState` → `Unreachable`; a `holders`
  test prints an `event` row, as text and under `--json`. → both pass; the full
  push gate (rehearsal) passed on this tree.
- Phase 3: `cargo test --workspace` in relais-fabric against a real Postgres →
  the suite above passes against the primary; the schema applied twice, and
  over a database holding 0001 to 0004 with rows, keeps them and any
  `tenure_epoch` below its `epoch`; the previous image's claim statement for
  holder A, B, then A turns A's first token into `LeaseLost`; while another
  connection holds the lease's lock, `write_fleet_row` waits; a pod's token is
  refused `beat_node`. CI's `conformance` job is green. → `scripts/conformance.sh`
  on a real Postgres against the v0.124.0 tag, 102 passed, 0 failed;
  `cargo test --workspace` alone, 99 passed; without
  `FOR UPDATE` the lock-wait test fails; the job is green on relais-fabric #19.
- Phase 4: the pod's `containerStatuses` → both `imageID`s are the digest of the
  relais-fabric merge, `ready` true, `restartCount` 0 after 10 minutes; `psql` on
  its database → the four `fleet_*` tables and `lease.tenure_epoch`, which only
  the new binary creates. No authenticated call from the Mac: its operator
  door is homelab an-t151. → homelab #2535 merged 22:35 UTC; the new pod was
  Ready by 22:41, both `imageID`s `sha256:aa4c8a2b839b…`; ready, 0 restarts at 22:51; the four tables,
  `tenure_epoch` and the `lease_tenure` trigger exist, no lease has a null
  tenure, and both leases from before the rollout are kept.

## Implementation review
Phase 1, round 1: four `approve-with-changes`, every finding fixed. Delta on the rebased tree:
- implementation-review (opus, 172k, 41 s): approve-with-changes; all nine resolved; the plan's record is fixed here; two overlong lines, deliberate: wording, after the Delta.
- backend (sonnet, 75k, 37 s): approve. lang:rust (sonnet, 71k, 26 s): approve.
- architect (sonnet, 58k, 27 s): approve; the tick tickets read the types in `fleet.rs`, since Behaviour shows the old row.
- Phases 3 and 4: relais-fabric's three reviewers and homelab's two passed; each pointer plan holds the lines.
- Phase 5: implementation-review (opus, 69k), backend and architect (sonnet, 57k, 46k) approve-with-changes, lang:rust approve: both leftovers and the claims' wording fixed in the ticket.

## Outcome
Done. relais v0.124.0 (#1411, #1414) defines the fleet rows, relais-fabric #19
serves them, and homelab #2535 rolled the primary out to that build.

<!-- panel: repos=relais,relais-fabric,homelab adds=contract reviewers=backend,architect,lang:rust,platform,po,tui,unix body-sha=2c593d084126 -->
