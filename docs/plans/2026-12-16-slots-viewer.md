---
status: active
branch: feat/slots-viewer
repos: [relais]
adrs: []
plan-id: p-01MA03VCCMH1KTWJ64JA7V731X
---
# relais slots: a live slot-queue viewer in an `orchestrator` herdr space

## Review panel

📄 Full reviews: [round 1 and round 2 reviews](2026-12-16-slots-viewer.reviews.md)

👉 **Decide:** none — approve if a first cut with holders, age and queue position (no wait reasons) is what you want, in two PRs.
📍 relais · 2 phases · 2 PRs · 1 step for you · next: Phase 1. Panel: backend, rust, unix, tui, architect, po (sonnet).
**Changed by review:** shared `cli/tui/` module and `read_slots` resolver; `orchestrator.rs` with tick lock and throttle; tty, exit-code and stale-frame rules.
**Verdicts:** 6 approve-with-changes, round 2 four approve-with-changes; 2 rejected (drop `?`, gate Phase 2 on use); 9 carried; words 712 → 955 (×1.34); remove 1 rejected, merge 1 accepted.

## Picture

```
 today                         after this plan
 -----                         ---------------
 slots: held, queued           slots: held, queued
   |                             |
   `--> capacity (a number)      +--> relais slots (live bars + queue)
                                 |
 tick --> programme tabs         `--> tick --> orchestrator / slots pane
```

Slot holders and the waiting queue, today visible only as one number, become a live viewer that the tick keeps open in its own herdr space.

## Context

The host's slots (greengate's `greenharness-slots`) gate every heavy job on this Mac. The person cannot see who holds a slot or what waits: only `relais programme capacity --json` (a number) exists. f190 gave each programme tab a `map` pane; the same pattern gives the harness a central dashboard. The person asked for a graphical slot queue (one block per pool) in a herdr space named `orchestrator`, "the dashboard of the factory, only for what runs on this Mac". The name is the person's word and is one constant.

## Decided (reversible, not asked)

- `relais slots [--once] [--ascii] [--width N --height N]`, shaped like `relais programme graph`. Full-screen only when stdin and stdout are both terminals; otherwise one plain frame, never reading stdin or emitting escapes. Below 40x8 it says "terminal too small".
- Keys: `?` help overlay (any key closes), `q` quit; any other key shows "no such key; ? for help" (the f190 lesson). Exit codes: 0, 1 runtime failure, 2 usage, 128+n on a signal. EPIPE exits quietly.
- Read-only, no admission lock, refresh 1 s, redraw only on change, header stamp "updated HH:MM:SS". Precedence: flags, environment (`NO_COLOR`, `RELAIS_GRAPH_ASCII`), config, defaults; ASCII when `TERM=dumb` or a non-UTF-8 locale.
- No cross-repo change: `greenharness-slots` exports `status_in_on` (holders) and `queue_in` (waiting jobs). Those two are the only entry points. Wait reasons live in greengate's journal: first cut shows holder, age and queue position.
- Lock-free reads can tear: a failed read keeps the last frame marked stale; with no usable first read `--once` exits 1 with the cause on stderr, never an empty frame that reads "no holders". Held above cap draws the extra holders.
- Only `JobState::Waiting` entries are numbered; `Gone` ones show dim. Ages saturate on the `u128` ms values.

## Phases

### Phase 1: the view and the command (with docs, one PR)

Files: `crates/relais/src/programme/slots_view.rs`, `crates/relais/src/cli/slots.rs`, `crates/relais/src/cli/tui/mod.rs`, `crates/relais/src/cli/programme/graph/tty.rs`, `crates/relais/src/cli/programme/capacity.rs`, `crates/relais/src/programme/graph.rs`, `docs/cli.md`, `changes/slots-viewer.md`

- The terminal shell of `graph/tty.rs` (guard, signal restore on SIGINT, SIGTERM, SIGHUP and panic, resize, key loop) moves into `cli/tui/`, used by `graph` and `slots`. The cell, glyph and palette types move out of `programme/graph.rs` into a shared render module.
- `read_slots` and `slot_settings` in `capacity.rs` are split into a resolver returning `(dir, sizing, machine)`, one pool per `(dir, sizing)`, and a thin wrapper that keeps `capacity`'s tests green. The view takes a `Vec<PoolView>` and knows nothing of programme demand.
- Per pool: a bar of `cap` boxes (`[#]` held, `[ ]` free, never colour alone), a holder line each (`repo · command · age`), then the queue (`#1 repo · command · waited`). An empty pool reads "0 held, 0 waiting". Long text is cut with an ellipsis keeping `#n` and age; more lines than rows give "+N more". Footer legend fits 80 columns.

### Phase 2: the orchestrator space (second PR)

Files: `crates/relais/src/programme/orchestrator.rs`, `crates/relais/src/programme/herdr.rs`

The tick's `sweep` calls an idempotent `ensure` (look up by name, then create) for a workspace `orchestrator` with one tab `slots` running `relais slots`; it uses `open` and `close_up`. `reap` skips that workspace by constant. The tick is the only writer of this workspace and runs `ensure` under its existing tick lock (if it has none, `ensure` takes one), and re-looks-up after create, so two overlapping ticks leave one workspace. A pane that exits within 5 s of creation (an installed binary without `relais slots`) is not re-created more than once per 5 ticks, counted in a stamp in the tick's watch directory like `stamp_skip`; a pane the person closes later is re-created at once. The tick logs each create or skip. `disabled()` does nothing.

### 🧑 Your steps

- `brew update && brew upgrade relais`, then restart the `relais-tick-loop` pane — because the tick that opens herdr panes runs the installed binary, which a repository merge does not upgrade.

## Non-goals

- Wait reasons and per-reason wait time (the greengate #672 journal), a `--json` output: later tickets.
- Promoting or killing a job from the viewer; any write to the slot directory.
- Other dashboard panels: the `orchestrator` space is built to take them later.

## Code review

- relais: backend, lang:rust, unix, tui, architect

## Verification

- Person check: open the `orchestrator` space with one job held and one queued; the pane shows 1 filled box, the holder line and `#1` within 2 s of the change.
- Unit tests of `slots_view`: empty, all held, held above cap, queue of 3 with a `Gone` entry, two pools, `--width 40`, 80x24 with 12 queued ("+N more"), ASCII, no escapes under `NO_COLOR`.
- Integration over a temp slot directory: `slots --once --ascii` prints holders and queue without raw mode; `--once | head -1` exits 0 without a panic; `</dev/null` prints one frame; SIGTERM exits 143 with the normal screen restored; a renamed slot directory shows stale, then recovers.
- `--once` on this Mac matches `amont slots`.
- Fake-`Api` tests for `ensure`: absent creates, present is a no-op, a closed pane is re-created, `disabled()` does nothing, two overlapping ticks make one workspace, `reap` and `close_up` on a programme tab leave `orchestrator` alone.
- Old-binary case: at most one pane per N ticks, skip logged. Rollback if the tick creates more than 1 `slots` pane per hour or tick time rises over 10%.

<!-- panel: repos=relais adds=cli reviewers=backend,rust,unix,tui,architect,po body-sha=12e3093dc751 -->
