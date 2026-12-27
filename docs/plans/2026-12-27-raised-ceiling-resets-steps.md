---
status: active
branch: prog/fleet-orchestrator/elfin-magpie-a-raised-shared-ceiling-resets-every-node-s-step
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/elfin-magpie-a-raised-shared-ceiling-resets-every-node-s-step
plan-id: p-01MAVNXTNBCA47WFEJ0Z0VWAZT
---
# Raised ceiling resets steps

## Review panel

📍 relais · 1 phase · 919 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
none — approve if a peer's raise may drop the step without an event line on billed nodes.
**Changed by review:** only a figure from the row counts as a raise; the week's share is recorded; a plain `start` leaves the record alone.
**Verdicts:** backend approve on the final body, 2 approve, 1 approve-with-changes, codex approve-with-changes; 3 carried into implementation; words 671 → 919 (×1.37).
📄 Full reviews: [reviews](2026-12-27-raised-ceiling-resets-steps.reviews.md)

## Picture

```
 Mac                        primary               homelab (at downshift)
 ---                        -------               ----------------------
 start --ceiling-micros     control row
 resets its own step ---->  higher figure ----->  tick reads the figure
                                                  budget.json: judged at 100
                                                  row now says: 1000
                                                  1000 > 100: measure again
                                                  downshift -> normal
```

A node remembers the figure its step was judged against. When the shared figure
it reads is higher, the step is measured again instead of only rising.

## Goal

When one node raises the shared ceiling, every other node that had downshifted
returns, at its next tick, to the step its spend earns against the new figure.
Today only the node that ran `orchestrator start` does; the others keep the
cheaper models until 00:00 UTC.

## Non-goals

- A node on `shared_state = "local"`: its step moves as today. A tick run by hand
  with another budget in its environment must not reset the step.
- A lowered ceiling: the next tick already enters the higher steps.
- The 5-hour window's step on subscription spend, which a ceiling never lifts.
- The trip and the stop, which read the row already.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

1. `budget.json` gains `limit_micros`: the figure the day's step was last judged
   against. On every deployment, the tick and the reassessing paths of
   `orchestrator start` write it atomically with the step evaluated against it.
   A plain `start`, and subscription `start --every-day`, preserve the budget
   record because they do not reassess its step; neither consumes a pending raise.
   Absent (an older record) reads as "not known" and never counts as a raise.
   On subscription spend it is the share judged (the lift, else the week's pace), so a first lift
   compares against the pace.
2. **A raise** is: the switch is shared, the record is of the same UTC day, and the
   figure in force from the row is above the recorded one. On billed spend that
   figure is today's lift, else the standing ceiling. On subscription spend it is
   today's lift only: the week's pace is the node's own figure.
   A figure from this node's environment (the row holds no standing ceiling and there is no lift)
   is recorded but never counts as a raise; the tick is told the figure's source.
3. On a raise the tick measures the day's step afresh, under the lock it already
   holds. The step can fall as far as the spend allows, and no further: a spend
   still at 90% of the new figure stays at `downshift`. As in `reset_step`, only steps above the step
   held before the raise append an event: a held or lower step pages nothing again.
   The daily warnings still print, a failed write is said on stderr and the trip still runs, and the
   tick does not print the `--ceiling-micros` window lines of `start`.
4. What it says is what `start` says today. Billed: one stderr line
   `budget step: downshift -> normal (USD 90.00 of 1000.00, was 100.00)` (`was` is the recorded figure), no event. Subscription: one
   `budget_lift` event, `new ceiling for today: …`; the window's step still holds.
5. An unreadable record is not a raise: it holds at `downshift` or higher, as today.
6. The next tick finds the figure equal to the recorded one: the step only rises again.

## Phases

- [x] Phase 1 — the record, the raise, the two-node tests and the docs:
  `crates/greenlift-programme/src/programme/budget.rs`,
  `crates/greenlift/src/cli/orchestrator.rs`, `docs/SPEC.md`, `docs/shared-state.md`,
  `features/work-programme-tickets.md`, `changes/raised-ceiling-resets-steps.md`

## Verification

- Through `tick_fleet`, so the lift mirror and `fleet_figures` run. Two billed nodes over one `FakeState`: homelab ticks at 90 of 100 (`downshift`), mac runs
  `start` with 1000 for today, homelab ticks again → `normal`, no new event line.
  → normal, figure 1000, events unchanged, `budget step: downshift -> normal (USD 90.00 of 1000.00, was 100.00)` once (`a_ceiling_a_peer_raised_for_today_…`).
- The same with `--every-day` → `normal`.
  → normal, figure 1000 (`a_standing_ceiling_a_peer_raised_lifts_the_step`).
- Between the peer's raise and homelab's next tick, run plain `start` on
  homelab: its old step and `limit_micros` remain unchanged; the tick still
  detects the raise and reaches `normal`.
  → record unchanged, then normal (`a_plain_start_leaves_a_pending_raise_for_the_tick`).
- A raise to a figure the spend still fills to 90% → stays `downshift`, no new event line.
  → downshift, figure 101, events unchanged (`a_raise_the_spend_still_fills_keeps_the_downshift`).
- After the raise, more spend at the new figure → the step rises again, one event per step.
  → at 860 of 1000: `warn`, `downshift`, not repeated by a second tick.
- `limit_micros` in `budget.json` equals the figure judged after `start`, after the raising
  tick and after an ordinary tick (billed and subscription).
  → equal in each test above and below.
- A subscription node with a raised lift → the day's step falls with one `budget_lift`;
  a window step above it holds.
  → one `new ceiling for today: downshift -> normal`; under a window step the day's step is normal, the step `downshift_all`, no lift event (`a_window_step_holds_over_a_raised_lift`).
- A subscription node downshifted by its week's pace, with no earlier lift, then a lift above that
  share → the day's step falls.
  → normal, one lift event (`a_first_lift_above_the_weeks_share_lowers_the_day_step`).
- Local state, a second tick with a higher budget → the step stays.
  → downshift (`a_nodes_own_higher_budget_never_lowers_the_step`).
- Shared state with no standing ceiling, a second tick with a higher budget → the step stays.
  → downshift (same test).
- A record without `limit_micros` → no reset at the first tick, and the figure is recorded.
  → downshift, figure recorded (`a_record_without_a_figure_is_not_reset_and_gets_one`).
- `cargo test -p greenlift-programme budget`, `cargo test -p greenlift orchestrator`,
  `cargo test -p greenlift --test fleet_ceiling`, clippy → pass.
  → 46, 49 and 24 passed on the final code, after the rebase; clippy clean at the commit gate. No full suite finished (see the ticket).

## Rollback

Revert the pull request. An older binary ignores the new field.

## Decision log

- 2026-12-27 — remember the figure in `budget.json`, not a "raised" mark on the control row:
  each node compares alone, so a node asleep during the raise resets when it wakes, and the
  row and the deployed primary do not change. decided-by: agent (ADR-0080)
- 2026-12-27 — shared primary only: on local state the figure comes from the environment, which
  differs between a hand-run tick and the launchd one. decided-by: agent (ADR-0080)
- 2026-12-27 — the branch also carries the fleet pack's refresh, in its own commit.

## Implementation review

- implementation-review: approve on the third round; 8 findings fixed (two blocking: an output parameter, a catch-all match arm).
- backend: approve on the delta; 1 low `deliberate:` a tick racing this node's own lowering `--every-day` corrects itself at the next tick.
- lang:rust: approve on the delta; 2 low fixed. unix: approve.
- tui: approve on the third round; 3 fixed; `start --help` unchanged, `deliberate:` outside the ticket.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=7f379a533935 -->
