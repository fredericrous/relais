---
status: done
branch: prog/follow-ups/mighty-flurry-cap-concurrent-headless-runs-by-load-and-find-wh
repos: [relais]
adrs: [ADR-0021, ADR-0022]
ticket: relais:follow-ups/mighty-flurry-cap-concurrent-headless-runs-by-load-and-find-wh
plan-id: p-01MAMNM5AP74BB4KZ4GH23VHQT
---
# Cap event runs by load

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 3 phases · shipped in this PR · next: none. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: usage limit, not run.
**Changed by review:** one tally of places per drive, reserved before any run; hung runs left out; dry runs counted.
**Verdicts:** 1 approve, 3 approve-with-changes; 4 carried; words 937 → 1250 (×1.33, blocking fixes); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-24-cap-event-runs-by-load.reviews.md)

## Picture

```
tick
 |- walk   > ticket sessions    capped: slots + headroom, load gate
 `- finish > event model runs
      today: 3 or 6 per map, no host cap, no load gate
      after: slots + headroom on the host, the same load gate
```

The tick's two ways of starting a headless run, and what limits each one.

## Goal

No ticket session or event model run of the tick starts while the host is
overloaded, and event model runs have one host-wide cap. The cause of the 1-2 h
runs is recorded in the ticket.

ADR-0021 (relais 0.120.0) capped ticket sessions. Two gaps remain, measured on
2026-12-24:

- **Event runs are uncapped on the host.** The first pass of 0.120.0 started
  about 31 model runs over many maps in about 30 s; 28 were alive 4 min later
  and the 1-minute load read 357 to 449. The limits are per map (3 judgement,
  6 `done` a pass).
- **The load gate reads open when no slot is held.** `slots::admission`
  answers `Open` for an empty pool, which is right for a slot waiter (one job
  must always run) and wrong for a launch: `programme capacity` said
  `load_gate: "open"` at load 357.

## Non-goals

- The slot queue's own admission and the `relais slots` viewer.
- `watch`'s relay and wait runs: 3 a tick and 60 a day for the whole host
  already. They are counted, not gated.
- Shortening the waits inside a run (land, CI). The cause is recorded and the
  change is listed for its own ticket.
- Fixed slot sizing (`greengate.hostSlots <n>`): never shut by load, as today.

## Code review
- relais: backend, lang:rust, unix (tui left out: two status lines change)

## Behaviour

1. **Launch gate.** `load_gate` with slots held is unchanged. With none held
   and automatic sizing it is shut when the 1-minute load is at or over the
   limit of a full pool, `load_limit(cores, jobs of cap weight-1 holders)`:
   6 cores and 3 slots of 2 jobs give 30. A lower limit would hold launches on
   a host that is merely in use (17 was read with no build running).
   An unreadable load stays unknown and shuts nothing. The rule
   lives in `load_gate_at`, not in `admission`, so the viewer is unchanged; the
   unit test that pins an open gate with no slot held is rewritten.
2. **Event runs.** Each drive has one tally of event-run places, shared by all
   its maps: `cap - live - taken`, and none while the gate is shut. The cap is
   the host session cap (slot cap + headroom; 1 with no slot manager). `live`
   counts the entries of every `<state>/drive/*/events.json`, `_roots`
   included, whose process lives and that started under `STALE_SECS` (6 h) ago,
   so hung runs cannot close the cap for good. The gate and `live` are read
   once, when the first map asks; `taken` counts the starts since, and a dry
   run's would-starts, so it says what a real pass does. It is a count beside
   the ticket sessions', so finishing work never waits for one of them to end.
3. A run held back changes nothing: no attempt, no day count, the event stays
   pending and the next tick tries again. The map says one line a pass, and its
   summary carries it instead of `nothing to start`:
   `held back 4 event runs: load 381 >= 14; the next pass retries` or
   `held back 1 event run: host has 5 of 5 event runs; the next pass retries`.
4. A map whose `ended` or `held` event is held back starts no ready ticket,
   as with the per-pass cap today. A map reserves a place for each such event at
   prepare time. Today a map that starts no ticket finishes inside its prepare
   (`prepare.rs`); it now finishes after the walk, in map order with the kept
   ones, without joining the walk, its lock held until then. So every map has
   reserved before any run starts, and `done` runs and other maps cannot take a
   reserved place. A reservation is used by its event's start, or given back when
   its map ends without starting it (skip, failed start, interrupt, error).
5. A store that cannot be read is said on stderr once a drive, with its path,
   and left out of the count: it must not stop every map's folds. The lock
   files beside the stores (`NotADirectory`) and absent files are skipped
   silently. Two drives at once can overshoot by what each starts between the
   other's count and spawn; the next pass sees them.
6. The words `host slots shut: load …; see relais slots` become
   `load too high to start: load 381 >= 30`, since the viewer can show open
   slots at that moment.

## Phases

- [x] Phase 1 — the launch gate over an empty pool, and its words:
  `crates/relais/src/cli/slots/mod.rs`,
  `crates/relais/src/cli/programme/capacity.rs`,
  `crates/relais/src/cli/programme/drive/queue.rs`
- [x] Phase 2 — the host count and gate of event runs, with tests:
  `crates/greenlift-programme/src/programme/drive.rs`,
  `crates/greenlift-programme/src/programme/drive/event_places.rs`,
  `crates/relais/src/cli/programme/capacity.rs`,
  `crates/relais/src/cli/programme/drive.rs`,
  `crates/relais/src/cli/programme/drive/events.rs`,
  `crates/relais/src/cli/programme/drive/tick.rs`,
  `crates/relais/src/cli/programme/drive/prepare.rs`,
  `crates/relais/src/cli/programme/drive/main_red.rs`,
  `crates/relais/src/cli/programme/drive/queue.rs`,
  `crates/relais/tests/programme_drive.rs`
- [x] Phase 3 — record and docs, and the ticket's Resolution with the cause:
  `.adr/records/0022-one-event-run-cap-for-the-host.md`, `.adr.yaml`,
  `.adr/records/HEADS.md`, `claude-plugin/skills/programme/SKILL.md`,
  `features/work-programme-tickets.md`, `crates/relais/src/cli/mod.rs`,
  `changes/cap-event-runs-by-load.md`,
  `docs/programmes/follow-ups/mighty-flurry-cap-concurrent-headless-runs-by-load-and-find-wh.md`

## Verification

| Check | Expected | Observed |
| --- | --- | --- |
| unit: gate, no slot held, load at the full-pool limit / just under / unread | shut / open / unknown | shut / open / unknown |
| unit: gate, fixed sizing, load 490 | open | open |
| unit: tally under the cap, at the cap, shut; reserve, take, give back | free counts match; never negative | as expected; also a failed spawn frees the place, a failed store write after a spawn does not |
| unit: live count with a live, a dead and a 7 h old entry, a lock file and a corrupt store | 1, one warning | 1, one unreadable store named |
| test: every event held back | no run, event pending, attempts and day count unchanged, no launch on an `ended` event, the summary names it; the next pass with room starts it | as expected (`a_gate_shut_after_a_reservation…`, `live_runs_at_the_cap…`) |
| test: two maps, one place, an `ended` event each, real and dry | one run (or would-run); the other map launches no ticket | as expected; the other map says `held back launches: 1 ended/held ticket(s) wait` in both passes |
| test: one place; a first map with a `done` event and no ready ticket, a later map with an `ended` event | the `ended` run starts; the `done` one is held back | as expected |
| test: the binary, with live runs at the cap in another map's store | starts no event run and says the count | no run; `held back 3 event runs: 1 of 1 event run places taken` |
| `make check` | green | no single run was green: two runs stopped at `twenty_parallel_claims_exit_zero_and_write_one_value` (claim lock held 2 s). Every other target, msrv, audit and plugin (649) pass on base f2344dfe, before the last rebase (which brought CI scripts only), and that test's file passes run alone. The test also fails on a build of `origin/main`: in 15 interleaved rounds 0 there and 4 here, in 50 more 4 there and 3 here |
| pilot: built binary, `programme capacity --json` and `drive --all --dry-run` on this host | gate and lines match `uptime` | load 8.06, limit 30: `open`, host cap 5. With an empty slot pool and one core, load 7.58: `load too high to start: load 8 >= 5`; 0.120.0 prints no such line. The dry run exits 0, every map `stopped (person)`, so it exercised no held-back run |

## Notes for the reviewer

- Seam: `Pass` holds `&EventPlaces`, the drive's tally (`Cell`s: reserve, take,
  give back), built in `drive_with` over an injected host reading, so a unit
  test gives it any cap, live count or gate. The pure tally lives in
  `event_places.rs` in greenlift-programme.
- The count reads each `events.json` through `drive::Store::read` and judges a
  process with `greenlift_core::procs::same_process` (pid and start time), as
  `alive` does. The host held 815 entries in 38 stores on 2026-12-24.
- Fairness: the maps' order is close to fixed, so under a long shortage the
  last ones wait longest. The measured demand is about half the places (mean
  run 759 h / 2313 = 19.7 min, 193 a day, against about 365 a day at 5 places),
  so a backlog drains and no rotation is added.

## Rollback

Revert the change; no state is written that an older relais reads.

## Decision log

- 2026-12-24: the load gate is read before every start, not once a drive as
  Behaviour 2 says: the runs a pass starts raise the load themselves.
- 2026-12-24: the words are `5 of 5 event run places taken`, not `host has 5 of
  5 event runs`: a place can be reserved with no run alive yet.
- 2026-12-24: a place is a drop guard. It is taken as soon as its run is alive,
  before the store is written.
- 2026-12-24: the claim-lock test that failed `make check` is left as it is. It
  fails on `origin/main` too, and this change touches no claim code; the
  ticket session's report lists it as a leftover to file.

## Implementation review

- implementation-review (opus): approve-with-changes, 4 rounds; all fixed. `make check` deliberate: see its row. 430k, 296 s.
- backend (sonnet): approve; swallowed slot cause, leaked place, weak spawn test fixed. 216k, 138 s.
- lang:rust (sonnet): approve; drop guard, named count, test layout fixed. 160k, 76 s.
- unix (sonnet): approve; help and skill wording fixed. 145k, 95 s.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=c5584c81c378 -->
