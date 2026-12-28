---
status: done
branch: prog/fleet-orchestrator/tonal-pier-a-node-lowering-its-ceiling-mid-tick-can-run-a-w
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/tonal-pier-a-node-lowering-its-ceiling-mid-tick-can-run-a-w
plan-id: p-01MAY5DX2DC384B4CHPGW11KNH
---
# Lowered ceiling lag is kept

## Review panel

📍 relais · 1 phase · 701 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Verdicts:** 3 approve-with-changes, 1 approve; codex approve-with-changes; 5 carried into implementation; words 476 → 701 (×1.47).
👉 **Decide:** none — approve if a wrong step for about a minute is cheaper than a second read under the lock.
**Changed by review:** a raise races the same way; the trip is tested against the row; the docs name what a person sees.
📄 Full reviews: [reviews](2026-12-28-lowered-ceiling-lag-is-kept.reviews.md)

## Picture

```
 tick (this node)            start --every-day (this node)
 ----------------            -----------------------------
 reads the row: 1000
                             row: 100
                             budget.json: downshift, judged at 100
 takes the lock
 1000 > 100: "a raise"
 budget.json: normal, 1000   <- wrong for this pass
 next tick reads 100
 budget.json: downshift, 100 <- right again
```

A tick that read the old ceiling just before this node lowered it undoes the
lowering's step for one pass, and the next tick restores it. A raise races the
same way: the older, lower figure re-enters its steps for one pass.

## Goal

A billed node that changes its own ceiling with `start --every-day` while its
tick is running can hold the wrong step until the next tick: too low after a
lowering, too high after a raise. The lag is kept, said where a person looks
for it, and pinned by a test.

## Non-goals

- Any change to how the tick or `start` computes a step.
- `start --ceiling-micros` for today only: the tick reads that lift under the
  lock, so it does not lag.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

1. The tick reads the row's figure before it takes the orchestrator lock, since
   no call to the primary is made under it. When this node's `start --every-day`
   lowers the ceiling in between, the tick sees its older, higher figure over
   the recorded one and takes it for a raise. The step falls for that pass.
2. The next tick reads the lowered figure and enters the right step. The steps
   it enters append their event lines a second time.
3. The trip is not affected: it judges the row. After a raise, the tick judges
   its older, lower figure: the step rises for that pass, `warn` and `downshift`
   lines can be appended again, and the next tick takes the raise and falls.
4. `orchestrator start --help` says it under `--every-day`, as a second doc
   paragraph so `-h` does not change: "A tick already running on this node may
   judge the old figure for that pass. The next tick corrects the step; nothing
   to do."
5. `docs/SPEC.md` and `docs/shared-state.md` say why, that a session launched in
   that pass keeps its model until it ends, and name what a person sees: the tick's
   `budget step: ... (USD x of <higher>, was <lower>)` line, then the `warn` and
   `downshift` events repeated at the next tick. No action is needed.

## Phases

- [x] Phase 1 — the test, the help line and the docs:
  `crates/greenlift/src/cli/orchestrator.rs`, `docs/SPEC.md`,
  `docs/shared-state.md`, `changes/lowered-ceiling-lag-is-kept.md`, and the
  ticket's Resolution (`decided-by: agent (ADR-0080)`) in
  `docs/programmes/fleet-orchestrator/tonal-pier-a-node-lowering-its-ceiling-mid-tick-can-run-a-w.md`

## Verification

- A unit test over one `FakeState`: a standing ceiling of 1000 seeded with
  `switch.ceiling`, a tick at 90 → `normal`; the node's own `start --every-day`
  at 100 → `downshift`, figure 100; `tick_measured` with the older `Figure::Row`
  of 1000, and that figure as the deployment's budget, as `fleet_figures` hands
  it → `normal`, figure 1000; a `tick_fleet` → `downshift`, figure 100, with the
  `warn` and `downshift` lines appended twice in all.
- The trip: the same older figures at 101 spent, the row at 100 → a `ceiling`
  stop whose `ceiling_micros` is 100.
- The raise, from `downshift` at 100: the node's `start --every-day` at 1000 → `normal`;
  `tick_measured` with the older `Figure::Row` of 100 → `downshift`, figure 100,
  each line appended again; a `tick_fleet` → `normal`, figure 1000.
- The test fails when the older figure no longer counts as a raise: make
  `raised_from` answer `None`, run it, restore.
- `greenlift orchestrator start --help` from the built binary shows the new
  sentence.
- `cargo test -p greenlift orchestrator` and clippy pass.

Observed, 2026-12-28:

- The race, both ways, driven through `tick_fleet` with
  `FakeState::after_next_control_read` (the Codex finding) instead of direct
  calls of `tick_measured` → each step, figure and event line as above
  (`a_ceiling_this_node_changes_mid_tick_is_judged_at_the_old_figure_for_one_pass`).
- The trip, on its own `FakeState` → a stop at 100
  (`a_tick_behind_a_lowered_ceiling_still_trips_at_the_new_figure`).
- `raised_from` answering `None` → the race test fails. The figure read again in
  `tick_fleet` just before `tick_measured` → it fails. `trip` judging the passed
  limit instead of the row → the trip test fails. All restored.
- `--help` of the built binary shows the paragraph under `--every-day`; `-h` keeps
  the short paragraph, now wrapped by hand like `--ceiling-micros`. The wording changed in review: "may still use the old
  ceiling once", wrapped at 80 columns and pinned by a test.
- `cargo test -p greenlift --bin greenlift orchestrator` → 53 passed; clippy passed at the commit gate.

## Rollback

Revert the pull request: text and one test.

## Decision log

- 2026-12-28 — keep the lag rather than measure again at the lowering. The step is
  wrong for one tick (about a minute), then corrects itself, though a session
  launched in that pass keeps its model until it ends. It needs a change of ceiling
  between two reads and never touches the trip. Closing it needs a second read of the
  record or a call to the primary under the lock. decided-by: agent (ADR-0080)
- 2026-12-28 — the shipped help replaces item 4's quote: "A tick already running on this
  node may still use the old ceiling once. The next tick corrects the budget step; nothing
  to do." `-h` wraps the option's first paragraph by hand, as `--ceiling-micros` does.

## Implementation review

- implementation-review (opus): approve-with-changes on the delta; clippy result and closed status recorded, the help quote corrected in the Decision log.
- backend: approve on the delta; 2 low fixed (SPEC sentence order, a `holds-until:` line).
- lang:rust, unix: approve on the delta; the help wrapped at 80 columns, pinned by a test.
- tui: approve on the delta; 1 medium and 2 low fixed (wrapping, plainer wording).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=7c031d8d562d -->
