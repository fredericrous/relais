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
  then Phases 4 and 5. The implementation review has not run.
- Before figures for the Resolution. Most ticket sessions at once, from the
  launch records: 12 (21 Dec), 17 (22 Dec), 26 (23 Dec), 23 (24 Dec, part day).
  Admitted slot waits that met the load test, of all admitted: 80 of 224,
  129 of 196, 179 of 416, 58 of 246, on the same days.
- The `lemon-cave` ticket does its `drive/` edits on top of this ticket's
  merge, and takes ADR-0022; ADR-0021 is this ticket's.
