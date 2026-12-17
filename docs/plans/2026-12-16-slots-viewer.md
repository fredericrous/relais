---
status: done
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

Files (as built): `crates/relais/src/cli/slots/mod.rs`, `crates/relais/src/cli/slots/live.rs`, `crates/relais/src/cli/slots/view.rs`, `crates/relais/src/cli/tui/mod.rs`, `crates/relais/src/cli/host_slots.rs`, `crates/relais/src/cli/stdout.rs`, `crates/relais/src/cli/programme/graph/tty.rs`, `crates/relais/src/cli/programme/capacity.rs`, `crates/greenlift-programme/src/programme/render.rs`, `docs/cli.md`, `changes/slots-viewer.md`

- The terminal shell of `graph/tty.rs` (guard, signal restore on SIGINT, SIGTERM, SIGHUP and panic, resize, key loop) moves into `cli/tui/`, used by `graph` and `slots`. The cell, glyph and palette types move out of `programme/graph.rs` into a shared render module.
- `read_slots` and `slot_settings` in `capacity.rs` are split into a resolver returning `(dir, sizing, machine)`, one pool per `(dir, sizing)`, and a thin wrapper that keeps `capacity`'s tests green. The view takes a `Vec<PoolView>` and knows nothing of programme demand.
- Per pool: a bar of `cap` boxes (`[#]` held, `[ ]` free, never colour alone), a holder line each (`repo · command · age`), then the queue (`#1 repo · command · waited`). An empty pool reads "0 held, 0 waiting". Long text is cut with an ellipsis keeping `#n` and age; more lines than rows give "+N more". Footer legend fits 80 columns.

### Phase 2: the orchestrator space (second PR)

Files (as built): `crates/greenlift-programme/src/programme/herdr/orchestrator_space.rs`, `crates/greenlift-programme/src/programme/herdr.rs`, `crates/relais/src/cli/programme/watch.rs`, `docs/cli.md`, `changes/slots-orchestrator-space.md`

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

Phase 1 rows, input → expected → actual (2026-12-17, tree after commit 70d9d4d04):

- Unit tests of the view (`cli/slots/view.rs`, `live.rs`): empty, all held, held above cap, queue of 3 with a `Gone` entry, two pools, width 40, ASCII, escapes in a holder command, a bar with `cap = u32::MAX`, footer keeps `q quit` at every width 40 to 90 → pass: 247 tests in the `relais` binary target, 0 failed. The "80x24 with 12 queued" case runs at 80x8, because 12 jobs fit in 80x24.
- Integration over a temp slot directory (`tests/slots_once.rs`): `--once --ascii` shows the holder and the queued job; a reader that stops after one line leaves exit 0 and no panic; an unusable directory exits 1 with the cause → 3 of 3 pass.
- A failed read then a good one → a stale frame, then a clean one: unit test with an injected source (`a_failing_then_recovering_source_gives_a_stale_frame_then_a_clean_one`), not a renamed directory on disk.
- Signals on a real pty (by hand, `python3 -I` with `pty.fork`, not a committed test): `q` exits 0, Ctrl-C 130, Ctrl-C with the help overlay open 130, SIGTERM 143; the alternate screen is entered and left each time. The mapping 130, 129, 143 is also a unit test.
- `</dev/null` → one plain frame: 24 lines printed, exit 0.
- `--once` on this Mac against `amont slots` (03:47): both show 2 of 3 slots held and 3 waiting, with the same holders.
- `programme graph docs/programmes/phase8-learner --once`, with and without `--ascii`, against a build of the base commit `b8d844311` → byte-identical (636 and 544 bytes).
- `cargo clippy -p relais -p greenlift-programme --all-targets -- -D warnings` → clean.
- After the last rebase onto main (tree `0e2d517b7661`, with main's `bump`, `relaunch` and `find_session` beside this branch's `host_slots` and `stdout`): `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test -p relais --bins --test slots_once --test find_session` → 264, 3 and 1 passed, 0 failed (the source census and the capacity tests run in the bin target); `cargo test -p greenlift-programme` → 453 passed; `cargo check --workspace --tests --target x86_64-pc-windows-gnu` → finished. The `relais programme capacity --bumped` line on a built binary was not run by hand; the capacity tests cover it.

Phase 2 rows, input → expected → actual (2026-12-17):

- Fake-`Api` tests for `ensure` (`herdr/orchestrator_space.rs`): absent space → workspace, tab rename, `pane run` then `pane rename`; a space holding only the person's `relais-tick-loop` tab → one `tab create`, foreign tab and pane untouched; present viewer → no mutating call; seen then closed → made again at once; never seen → `Skipped` 1 to 4, made on the 5th; two racing ensures → one workspace; a failed `pane run`, `pane rename` or `tab rename` → what that call made is closed and the next tick makes it again; a busy lock → `Busy`, no call; an unwritable stamp → a state failure → 16 of 16 pass.
- `herdr.rs` tests: `reap` leaves the `orchestrator` space alone with an ended pane in it; `close_up` of a programme pane leaves it alone; the sweep ensures before it reaps and logs `slots pane created=…`; an unreachable herdr stamps the skip and does not reap; a viewer that fails to start, or a command that is unavailable, is logged and the reap still runs → pass. `disabled()` is the existing early return of `sweep`, unchanged.
- `watch.rs` test: the command is `exec <exe> slots`, quoted when the path has a space; a path with a backslash and an unknown path → `Unavailable` → pass.
- `cargo test -p greenlift-programme` → 480 passed after round 1; `cargo test -p relais --bins -- watch::tests` → pass; `cargo clippy -p greenlift-programme -p relais --all-targets -- -D warnings` → clean.
- Real herdr on this Mac (round-1 candidate, through a throwaway `#[ignore]` test calling `ensure` with `herdr::Cli`, removed before commit): first call → `Created("w0:p2")` in the person's existing `orchestrator` space `w0`, as a new tab `slots`; `relais-tick-loop` untouched; `herdr pane read` shows `relais slots  updated 21:08:52`, `host slots cap 3`, `0 held, 0 waiting`; second call → `Present`, stamp `seen`; `herdr pane close` then a call → `Created("w0:p3")` at once.
- Old-binary case on the real herdr, `exec /usr/bin/false` as the command: `Created`, `Skipped` 1, 2, 3, 4, `Created` → one pane per 5 ticks. The pilot panes were closed after.
- Left to the person, after the upgrade in Your steps (the tick runs the installed binary): the look at the pane with one job held and one queued (1 filled box, the holder line and `#1` within 2 s), and the rollback watch (more than 1 `slots` pane per hour, or tick time up over 10%).

## Decision log

- 2026-12-17: the plan said "no admission lock". `status_in_on` takes the lock briefly when it is free and never waits for it; `queue_in` is lock-free. The help and `docs/cli.md` now say so.
- 2026-12-17: the view is in `cli/slots/{mod,live,view}.rs`, not `programme/slots_view.rs`; the resolver is the neutral `cli/host_slots.rs` and the closed-pipe stdout rule is `cli/stdout.rs` over `ctx::write_text`, so `slots` no longer imports `programme` internals. The programme modules moved into `greenlift-programme` in t33.
- 2026-12-17: under `NO_COLOR` the live viewer uses `Palette::Unstyled` (no colour, bold or dim); `programme graph` keeps `Palette::Mono`. `NO_COLOR` is the only colour switch, with no `--no-color`, as for `graph`.
- 2026-12-17: the stdout error label is now "writing stdout", not "programme: writing stdout"; no file in the repository matched the old text.
- 2026-12-17: the shared `cli/tui/` still takes its cell and glyph types from the programme crate; they move to a neutral crate when a third viewer needs them. Wide glyphs count as one cell, which is documented and tested.
- 2026-12-17: `--width` and `--height` need `--once` on a terminal (exit 2 otherwise, documented). A signal exits 128+n through the CLI outcome layer, not by re-raising the signal.
- 2026-12-17: `--json` stays a later ticket; the "terminal too small" notice reads `terminal too small: WxH, need 40x8` so it fits a 39-column pane without wrapping.
- 2026-12-17 (Phase 2): the module is `herdr/orchestrator_space.rs`, a child of `herdr`, not `programme/orchestrator.rs`: that name is the kill switch, and the programme modules moved into `greenlift-programme` in t33. It does not use `open` or `close_up`, whose tab and map rules are for programme tabs; it uses herdr's helpers directly.
- 2026-12-17 (Phase 2): the tick has no lock of its own, so `ensure` takes a non-waiting lock in the watch directory (`orchestrator-space.lock`); a busy lock skips the tick's ensure.
- 2026-12-17 (Phase 2): the person already had a herdr space named `orchestrator` holding `relais-tick-loop`; `ensure` adds the `slots` tab to it and never touches a tab or pane it did not make.
- 2026-12-17 (Phase 2): the pane runs `exec <relais> slots`, so herdr closes it when the viewer exits (probed on the real herdr). A ~60 s tick cannot see "exits within 5 s", so the stamp's rule is "died before any later tick saw it": then it waits 4 ticks, one create per 5 ticks; a pane a tick saw and that is gone later is made again at once.
- 2026-12-17 (Phase 2): only an unreachable herdr (the first `workspace list` fails) stamps the skip and stops the sweep; any other ensure failure is one watch-log line and the reap still runs. The tick binary builds the command (`SlotsPane`) and refuses a path with a backslash or line break, which fish would read otherwise.
- 2026-12-17 (Phase 2): the labels `orchestrator`, `slots` and the stamp's name are one-way: renaming one later leaves the old space or pane in a running herdr. A running viewer is never restarted, so after `brew upgrade` it keeps the old binary until it is closed.

## Outcome

Phase 1 and Phase 2 are built and verified. The tick keeps `relais slots` open in herdr's `orchestrator` space once the person upgrades the installed relais (Your steps); the look at the pane and the rollback watch follow that upgrade.

## Implementation review

- implementation-review: approve after one Delta and one confirming Delta; the plan record, lock wording, Files line and one name fixed; 14 candidates fine.
- backend, lang:rust, tui, architect: approve-with-changes in round 1 and in the Delta; approve in the confirming Delta. unix approved at the Delta.
- Fixed: live-path tests, a closed-pipe test that can fail, a neutral `host_slots` and `stdout`, typed read errors, a bounded bar, `NO_COLOR` without bold or dim, the narrow footer, the signal-mapping test.
- Rebase Delta (three rebases onto main, additive conflicts in `programme.rs`, `mod.rs`, `ctx.rs`): all six seats approve; the one finding, no recorded check on the rebased tree, is the Verification row above.
- Deliberate: `--json` and a feature file stay later tickets; render types stay in the programme crate until a third viewer; a signal exits 128+n through the outcome layer.
- Phase 2, implementation-review: approve-with-changes in round 1 and the Delta (77k + 56k tokens, 65 s + 59 s); fixed: a viewer failure no longer stops the reap, the Phase 2 record, the logged departures, the `WAIT_TICKS` line, the "tick went on" suffix.
- Phase 2, backend, lang:rust, architect: approve-with-changes in round 1, approve at the Delta; fixed: run before rename with cleanup, typed `Failure`, enum `Stamp` and `Inside`, atomic stamp, no module cycle, the tick binary builds `SlotsPane`.
- Phase 2, unix and tui: approve-with-changes in round 1 and at the Delta; fixed: the fish backslash refusal and the log lines' remedies and `key=value` shape.
- Deliberate, after the Delta: a "lock held" doc line on the stamp writes, a shorter repeat of the `waiting=` line and a remedy on the `pane run` failure line (wording); a herdr that answers but refuses every step retries each tick, logged once per `SKIP_WINDOW` and caught by the rollback watch; the race fake covers workspace create only, the flock serialises ticks; a feature file stays a later ticket.

<!-- panel: repos=relais adds=cli reviewers=backend,rust,unix,tui,architect,po body-sha=12e3093dc751 -->
