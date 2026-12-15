---
status: active
plan-id: p-01M9XZ7GWEGVAJ97KVG4EVED59
branch: feat/herdr-live-only
repos: [relais]
adrs: []
---
# herdr shows only live work: close the pane, tab and space when a session ends

## Review panel

👉 **Decide:** none — approve if closing every finished or held pane at once is right, with the resume command kept in `relais programme launches`.
📍 relais · 3 phases · next: Phase 1 (`herdr.rs` close and sweep helpers). Panel: backend, rust, tui, unix (all sonnet-5-5); codex: not installed.
**Changed by review:** follower closes via a detached helper (self-close would SIGHUP it); liveness from the launch record; end line and resume command written to the launch record.
**Verdicts:** 4 approve-with-changes, 1 rework (resolved in round 2); 6 carried (`setsid(2)` in `pre_exec`, dead = session pid gone, open retry, drain arithmetic of 11 ticks, tab age source, test placement); words 522 → 629 (×1.2); remove 0, merge 0.

📄 Full reviews: [2026-12-16-herdr-live-work-only.reviews.md](2026-12-16-herdr-live-work-only.reviews.md)

## Picture

```
 launch -> space "repo" > tab "repo/slug" > pane "ticket" (follower)
                                               | session ends: DONE or HELD
                                               v
 end line -> launch log   close pane > empty tab? close > empty space? close
                                  ^
 tick -> reap: "[ended]" panes, dead-session panes, empty tabs, spaces
```

The picture shows a session's pane closing itself at the end, and the
sweep that clears what a dead follower left behind.

## Context

The orchestrator opens a herdr pane per ticket session. When the session ends (DONE or HELD)
the follower only renames its pane `<ticket> [ended]`. Ended panes are kept (`ENDED_CAP = 6` per
tab) and closed only when a later launch needs room in the same tab. Tabs and spaces are never
closed. Live state: the `relais` space holds 64 panes in 19 tabs, so "what is being worked on
now" is lost. Goal: herdr shows exactly the sessions that are running; a finished or held
session leaves nothing.

## Phases

- [ ] Phase 1 — close and sweep helpers: `crates/relais/src/programme/herdr.rs`.
  `close_up` lists first, then closes pane, tab and space outermost-last
  with a "not found" close counting as success. `reap` closes `[ended]`
  panes and any ticket pane whose launch record says its session is dead
  (liveness from the record, not the label; a missing or unreadable
  record counts as live), then tabs left empty and
  spaces left with no tab. Ownership: a tab is reaped only when every pane
  is a ticket pane or `[ended]`; a blank or foreign pane, a tab with no
  pane, and a tab younger than 60 s are never touched (the person's own
  `Perso` space stays). At most 8 closes per pass, so the shared `Cli`
  time budget holds and the backlog drains over ticks. Drop the
  `ENDED_CAP` logic in `split_pane`; `open` does not call `reap`.
- [ ] Phase 2 — follower closes itself: `crates/relais/src/cli/programme/follow.rs`,
  `crates/relais/src/cli/programme/launch.rs`. The end line and the
  `cd … && claude --resume` line are first written to the launch record,
  and `relais programme launches <slug>` prints both (a test asserts it):
  the pane no longer holds them. Closing the follower's own pane sends it
  SIGHUP, so `close_when_ended` spawns a detached helper (the current
  binary re-executed with `process_group(0)`, since macOS has no
  `setsid(1)`; stdio null; a hidden `relais programme close-pane <id>`) that runs `close_up`
  and logs any `note_cause`. Done and held close alike. Best effort: a
  failed spawn falls back to the `[ended]` rename; the follower's exit
  code is unchanged.
- [ ] Phase 3 — tick sweep and docs: `crates/relais/src/programme/mod.rs`,
  `CHANGELOG.md`. The tick calls `reap` once per tick behind the skip
  stamp; idempotent closes only, an unreachable herdr never changes the
  tick's exit code, and one watch-log line gives closed and failed counts.
  Tests with the fake `Api` in `herdr.rs` (order of closes, last pane
  closes tab and space, live sibling keeps tab, blank and foreign panes
  and young tabs untouched, dead-session pane reaped, cap of 8, not found
  is success, failure logged) and `follow.rs`; update tests that assert the
  cap or the `[ended]` rename (`crates/relais/tests/programme_claims.rs`).

## Non-goals

Changing how panes are opened or placed (space per repo, tab per programme).

## Code review

- relais: backend, lang:rust, unix (tui left out: no output change)

## Verification

- Unit tests above; `cargo test -p relais` and the greengate checks before push.
- Live: the `relais` space shows 64 panes in 19 tabs now; after a few ticks
  the counts equal the running sessions. A short detached ticket's pane
  appears, then vanishes at DONE and at HELD, with no process left (`ps`);
  `relais programme launches` shows the end line and resume command. A
  `kill -9` follower's pane is gone after one tick.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=83b52d92199b -->
