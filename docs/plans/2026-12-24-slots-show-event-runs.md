---
status: done
branch: prog/follow-ups/alpine-bakery-event-model-runs-count-against-the-host-session
repos: [relais]
adrs: [ADR-0021, ADR-0022]
ticket: relais:follow-ups/alpine-bakery-event-model-runs-count-against-the-host-session
plan-id: p-01MAMR1HES5VYFWYJ73BTW1R53
---
# Show event runs in slots, prove the backlog drains

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 3 phases · all done. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: not run, usage limit until 2026-12-26.
**Changed by review:** the count gets its own thread; the documented order is per map; `--once` names unreadable stores.
**Verdicts:** 3 approve, 1 approve-with-changes; 3 carried into implementation; words 772 → 940 (×1.22); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-24-slots-show-event-runs.reviews.md)

## Picture

```
stop lifted, 25 events queued on 5 maps, cap 5

pass 1  > 5 runs start   20 wait   slots: event runs: 5 of 5 running
pass 2  > 0 start        20 wait     (the 5 still run)
pass 3  > 5 start        15 wait     (the first 5 ended)
  ...
last    > 5 start         0 wait
```

How a backlog leaves the queue once a long stop is lifted: never more runs
alive than the cap, whatever the number of maps.

## Goal

After a long stop, queued events are released a few at a time under the host's
event-run cap; a test proves it over 25 events, the drive docs say it, and
`relais slots` shows the runs the cap counts.

The cap itself is built by the sibling ticket mighty-flurry (its plan
`2026-12-24-cap-event-runs-by-load.md`, ADR-0022): `cap - live - taken` places
for the whole host, none while load shuts it. This branch starts from
`origin/main` once that pull request has merged, and adds no second cap.

## Non-goals

- The cap, the load gate, the reservation of places: mighty-flurry's.
- One run per map for a backlog. An event's attempts, retries, day count and
  `HELD` answer are kept per event; a batched run would lose which ticket
  failed. Draining under the cap needs no new state.
- Rotation between maps, and listing each event run in the viewer.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

1. **The row.** The body of `relais slots` starts with one row, before the
   pools so that a long queue never pushes it off:
   `event runs: 4 of 5 running`. It is always shown when the count is known, `0 of 5 running`
   included. An unreadable store makes it `event runs: 4 of 5 (1 map unreadable)`, which fits the
   40-column minimum. A blank row follows it. The row is left out, never zero, when the count is unknown: the state
   directory cannot be resolved, its `drive` directory exists but cannot be
   listed, or the first background read has not ended. At or over the cap it is
   yellow, and the numbers say it without colour.
2. **The same count as the drive.** The number comes from the function the drive's cap
   uses (`live_event_runs`, with the same cap), so the two cannot disagree on
   what counts. A headroom variable set in only one of their environments still
   gives two caps; `docs/cli.md` says so. The reading is split from its printing in
   `crates/relais/src/cli/programme/capacity.rs`: the drive prints the
   warnings, the viewer never writes to stderr over its full screen. `--once` prints them on
   stderr (each unreadable store's path and error, or why the state directory
   cannot be resolved), keeps the frame on stdout and exits 0.
3. **Cost.** The live viewer reads it on its own background thread with its own
   receiver, at most every 5 seconds: about 38 stores are parsed, and a slow read
   delays neither a key nor a frame. A hung `ps` neither hides nor freezes the
   row. `--once` reads it once. A stale slot read hides the row, like the outside
   row.
4. **Backlog release.** No change of behaviour. The drive docs state it: events
   queued during a stop stay pending; each pass starts runs only for the free
   places, and the rest wait for the next pass with no attempt spent. `ended` and
   `held` runs reserve theirs map by map before any run starts; within one map the
   order is `ended`, `held`, `drained` and `main_red`, `relay` and `waiting`,
   `done`. It is not a host-wide order: maps share the places in the order the
   drive visits them. Each map also keeps its own limits: 3 judgement and 6
   small-model runs a pass, 60 and 200 a day.

## Phases

- [x] Phase 1 — the row: `crates/relais/src/cli/event_runs.rs` (the shared reading),
  `crates/relais/src/cli/host_slots.rs`, `crates/relais/src/cli/slots/` (`mod.rs`,
  `view.rs`, `live.rs`), `crates/relais/src/cli/programme/` (`capacity.rs`, `drive.rs`,
  `rearm.rs`), `crates/greenlift-programme/src/programme/drive/event_places.rs`,
  `crates/relais/tests/slots_once.rs`
- [x] Phase 2 — the backlog test: `crates/relais/tests/programme_drive.rs`
- [x] Phase 3 — docs: `docs/cli.md`, `features/watch-host-slots.md`,
  `features/work-programme-tickets.md`, `claude-plugin/skills/programme/SKILL.md`,
  `changes/slots-show-event-runs.md`, and the ticket's Resolution

## Verification

| Check | Expected | Observed |
| --- | --- | --- |
| test: binary, 5 maps with 5 ended sessions each, `orchestrator stop`, then a pass | 0 event runs | 0 |
| same world, stop lifted, `drive --all` at cap 5 while every run is kept alive | 5 runs; a second pass starts 0 more | 5, then 0 more; `slots --once` reads `5 of 5 running` meanwhile |
| same world, the runs let go, each pass once the previous runs' processes have exited, at most 10 passes | each pass with events left starts 1 to 5; 25 runs in all, one per event | as expected, every event at 1 attempt; 74 s |
| unit: row under the cap, at the cap, with an unreadable store at width 40, unknown, stale slot read | the three texts whole, yellow only at or over the cap; no row when unknown or stale | pass |
| unit: row on an 8-row screen with 17 waiters | still shown | pass |
| unit: live viewer with a hanging `ps`, the count changing between two reads 5 s apart | the row shows the first count, then the second | pass |
| test: `slots --once` with one live run seeded in a store | `event runs: 1 of N running`, nothing written | `1 of 3 running`, state tree unchanged |
| test: `slots --once` with one corrupt store | row on stdout with `(1 map unreadable)`, its path on stderr, exit 0 | pass; an unlistable `drive` directory leaves the row out |
| pilot: built binary, `relais slots --once` on this host while an event run is live, against a hand count | equal, at least 1 | 0 of 5, equal to the hand count of 0. No live run was possible: the orchestrator stop is on until this ships. The count of a real drive is the 5 of 5 above |
| `make check` gates | green | clippy and the commit gates green; `make lint-windows` failed on a Unix-only variant in the first CI run, then green after the fix; the CLI file census wanted `event_runs.rs`, added. Full local suite: green but for 3 signal tests (an artefact of `nohup`, green in the foreground) and `twenty_parallel_claims_exit_zero_and_write_one_value` (a lock timeout under load, 3 of 3 green alone) |

## Rollback

Revert the change; it writes no state.

## Decision log

- 2026-12-24: the saved candidate was applied once mighty-flurry had merged, and its listed review findings were fixed.
- 2026-12-25: the viewer takes the cap without probing the slots; the drive still reads the pool, and falls back to 1 with none.

## Implementation review

- implementation-review: approve-with-changes twice; code findings fixed, the Delta's two were this plan's text (107k + 71k tokens).
- After the CI fixes: Windows build, approve on a fresh round 1; census line, reviewed on its Delta by all five, no code finding.
- backend: approve on the Delta; the viewer's slot probe removed (99k + 37k).
- tui: approve on the Delta; row wording, next steps and blank row (52k + 39k).
- lang:rust: approve; two low findings fixed (57k).
- unix: approve, no finding (78k).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=5608c86e25cb -->
