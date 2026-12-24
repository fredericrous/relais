---
status: done
---
# Reviews: one session cap for the host, a factory lane first

## Round 1 (all on sonnet)

- backend, approve-with-changes (61k, 104 s): `adds=contract`; demand subtracted twice; dead claims (rejected: the tick runs `watch --end-dead` first); lifecycle; a refused claim starves the queue; missing rows; picture (rejected: the text carries it).
- rust, approve-with-changes (64k, 67 s): the same double subtraction; no data source for salvage; lenient machine.toml (rejected: every key there is strict); missing rows; a kept pass cannot borrow locals.
- tui, approve-with-changes (49k, 36 s): dry run grouped by map; no reason for a ticket passed over; busy text; two free counts; silent bad lane; negative free.
- unix, approve-with-changes (46k, 42 s): start-line order and JSON; signals between prepare and finish; busy lock stream and exit; safety of `ready-since.json`.

## Round 2

- backend, approve-with-changes (47k), then approve on the final body (23k): the walk had no source for outside demand.
- rust (56k), tui (38k), unix (26k): approve-with-changes, mediums and lows.
- architect, approve-with-changes (65k): `work.programme-map` must be named as amended.
- po, approve-with-changes (25k): the day-after measure and a stop condition.
- codex: usage limit, no review.

## Carried into implementation

1. A verification row with a want record of an unprepared map.
2. Rows for the order inside a tier, headroom precedence, no slot manager.
3. The no-slot-manager host line replaces the per-map `free = 1 - N` arithmetic; the reason and the sizing hint stay.
4. A map left with ready tickets says why even when the pass did something else, in text and in `--json` (`waiting`), with the busy-lock, stop-file, interrupted and failed-start reasons.
5. Under `--json` the start lines are not printed: stdout stays one document.
6. `slot cap + headroom` saturates.
7. An old binary also reports the unknown key on tagged tickets.
8. The Resolution lists the tickets tagged here and those to tag elsewhere, bumps standing in.

## Progress (2026-12-24)

- Phases 1 and 2 are committed as `db347d355`. Relais run
  `run-6635e4b567c07-dc4d` ended `cancelled`: its repair worker hit the wall
  time. The successor relais recorded, `run-6635f73a07812-eb84`, verified and
  reviewed the same candidate and ended `accepted`.
- The run also fixed a timing race in
  `a_held_event_is_judged_again_once_by_the_pass_after_rearm_rerun`
  (`tests/programme_drive.rs`). The test failed on the untouched base too.
- Next: Phase 3 (`start_order.rs`, `drive/queue.rs`, prepare / start / finish),
  then Phases 4 and 5. The review of Phases 1 and 2 is below.
- Before figures for the Resolution. Most ticket sessions at once, from the
  launch records: 12 (21 Dec), 17 (22 Dec), 26 (23 Dec), 23 (24 Dec, part day).
  Admitted slot waits that met the load test, of all admitted: 80 of 224,
  129 of 196, 179 of 416, 58 of 246, on the same days.
- The `lemon-cave` ticket does its `drive/` edits on top of this ticket's
  merge, and takes ADR-0022; ADR-0021 is this ticket's.

## Implementation review of Phases 1 and 2 (tree d3205b752b53)

Five reviewers, all `approve-with-changes`: implementation-review (opus),
backend, lang:rust, unix and tui (sonnet). Every finding below is OPEN: none
is fixed. Fix them with Phase 3, then review the finished tree as a fresh
round 1. Do not merge, release or install this tree on its own: the drive has
no `starts.lock` yet, and ADR-0017 still states the old formula.

1. [blocking] `tests/programme_capacity.rs:426`: rename `value` to
   `headroom_text` (`names.reveal-intent`).
2. [medium] Nothing tests `shut_by_load` and `read_load_gate`; only `judge`
   is tested, with a hand-built `LoadShut`. Split out a variant that takes the
   load and the clock; assert shut with a held slot at the limit, open with none.
3. [medium] The `0o600` case of the unreadable-claims test passes without the
   change: `store.holds` fails first. Test `live_work_claims` directly.
4. [medium] `read_load_gate` gives `None` for open, no pool and unreadable. Use
   `LoadGate { Open, Shut, Unknown }`, so that one failed read never ends a
   `load_shut` episode. Decide what an unreadable load is.
5. [medium] `free` in `--json` now counts session places, not slots. Say so in
   the `changes/` fragment, as a breaking change.
6. [medium] "slot" names two things in the text. Say "places" for the demand
   and cushion lines and in the `--ready` and `--bumped` help.
7. [low] Test that `live_work_claims` drops an expired claim.
8. [low] An empty `RELAIS_DRIVE_SESSION_HEADROOM` counts as unset.
9. [low] Reword the `capacity` help sentence on headroom; word the bad-value
   warning `ignored`.
10. [low] `shut_by_load` returns a tuple its caller rebuilds; drop `Default`
    from `HostReading`; rename the "two live claims count, open or not" test.
11. Check by hand: `keys()` now fails on an entry it cannot examine, and
    `programmes()`, `watch --all` and `watch --end-dead` read through it.
12. Phase 3 carries the drive's warning for a bad map `lane`.
