---
status: active
branch: prog/follow-ups/f297-idle-quiet-watch-costs-less
repos: [relais]
adrs: []
ticket: relais:follow-ups/f297-idle-quiet-watch-costs-less
plan-id: p-01MAMNHZDT8PRQTZ3V2P80GXC3
---
# Idle quiet watch costs less

## Review panel

👉 **Decide:** none — approve if a headless session needs no watcher and 1 s idle polling keeps the 2 s bound.
📍 relais · 3 phases · 1 release · next: Phase 1. Panel: backend, lang:rust, lang:typescript, tui, unix (sonnet).
**Changed by review:** dead-run grace keeps the busy pace; stamp before read, cache only parses; harness `support.ts` and a throwing `surfaces()`.
**Verdicts:** round 1: 5 approve-with-changes; round 2: 3 approve, 2 approve-with-changes; 3 carried; words 726 → 972 (×1.34, high findings and pass marks); remove 0, merge 0.
📄 Full reviews: [2026-12-24-idle-quiet-watch-costs-less.reviews.md](2026-12-24-idle-quiet-watch-costs-less.reviews.md)

## Picture

```
 session.start: surfaces() empty? ──yes──> no watcher
        │ no                                 │ session.attach
        v                                    v
   ensureWatcher <───────────────────────────┘
        │
        v
   relais quiet watch, each poll:
     entry (len, mtime, ino) unchanged ──> reuse the parsed entry
     entry changed ──────────────────────> read and parse it
     an event this poll ─────────────────> next poll in 250 ms
     8 polls with no event ──────────────> next poll in 1 s
```

A headless session starts the watcher only once a surface attaches; a
running watcher parses only the entries that changed, and slows down when
nothing happens.

## Goal

`relais quiet watch --protocol` runs once per Claude Code session with the
plugin. On 2026-12-23 there were 25, 17 under headless `claude -p` sessions
that have no screen; each polled every 250 ms and parsed every entry (about
2.5% of a core each). The ticket asks which of three cuts are safe, and to
build those, without changing what an interactive pane shows:

1. A headless session starts no watcher, if nothing there reads its events.
2. The poll is slower when no run of interest is writing.
3. An entry whose size and modification time did not change is not parsed again.

All three are safe and are built:

1. Every reader of the watcher's events draws (the pane in `pane.ts`, the
   status line and the toast in `ui.ts` and `quiet-watch.ts`); nothing in a
   headless session reads them. `$.session.surfaces()` is empty in a plain
   `-p` run (Claude Code 2.1.358 API). The plugin starts the watcher at
   `session.start` only when a surface is attached, and on `session.attach`
   otherwise, so a phone that joins a headless session later still gets it.
2. The watcher does not know which session's runs are of interest (the plugin
   filters by session), so "writing" is measured where it can be: a poll that
   yields any event keeps the 250 ms pace; after 8 quiet polls (2 s) it waits
   1 s between polls, except while an unclosed run has a dead pid (`dead_polls > 0`),
   which keeps 250 ms so `DEAD_GRACE_POLLS` does not stretch to 4 s (tested).
   A new run is then announced within 1 s, inside the
   ticket's 2 s bound; the heartbeat still goes out every 5 s. One accepted
   difference: the first poll after a pause covers up to 1 s of log under the
   same 10-line cap, so it may skip more lines than today.
3. The watcher keeps each entry's parse beside its length, modification time
   and inode (Unix), and reads the file again only when one of them changed.
   Writers replace entries by rename (a new inode) or rewrite them in place
   (a new mtime); either is caught.

## Phases

- [ ] Phase 1 — the watcher parses less and polls slower when quiet:
  `crates/relais/src/quiet.rs`. An `EntryCache` (id → stamp, parsed entry)
  pruned to the files present; `poll` takes it. The stamp is taken before
  the file is read (a write in between costs one extra read, never a stale
  entry), and only a successful parse is cached. `watch` picks the sleep from
  a pure `Pacer` that is told what each `poll` yielded (the heartbeat is not
  an event) and holds the quiet-poll count; constants `POLL_BUSY` 250 ms, `POLL_IDLE` 1 s,
  `IDLE_AFTER` 8. `DEAD_GRACE_POLLS` counts polls, so while any run has
  `dead_polls > 0` and is not closed the pace stays `POLL_BUSY`. Tests: a
  dead, unended run holds the busy pace until it is closed; an unchanged entry is not re-read (its file
  replaced by garbage with the same stamp still yields the old entry; a
  changed stamp yields the new one); the `Pacer` is busy, idle after 8 quiet polls, and busy again after one
  event; `POLL_IDLE` is under the 2 s announcement bound.
- [ ] Phase 2 — a headless session starts no watcher:
  `claude-plugin/hooks/register.ts`, `claude-plugin/hooks/fx.ts`,
  `claude-plugin/tests/spawn.test.ts`, `claude-plugin/tests/support.ts`
  (answers `session.surfaces` with `['terminal']` unless a test scripts `[]`,
  and gives `session.attach` its base answer). `ensureWatcher` runs at
  `session.start` only when `fx.session.surfaces()` is non-empty; an
  `on('session.attach', …)` hook calls `ensureWatcher`, which is idempotent, and returns `next(e)`. A missing or throwing
  `surfaces()` counts as attached: the watcher starts and `session.start`
  carries on.
  Tests, asserting on `engine.calls.quiet` (not `calls.spawn`): one when
  `surfaces()` throws; none with no surfaces; one after attach; one at start with a terminal; still one after an
  attach on top of a terminal.
- [ ] Phase 3 — docs and release note: `docs/quiet-runs.md` (the pace and
  the headless rule) and a fragment under `changes/`, from
  `amont changelog new`.

## Verification

| Check | Input | Expected |
| --- | --- | --- |
| CPU, before | origin/main binary, 17 live entries with static logs, 60 s | recorded |
| CPU, after | branch binary, same fixture, 60 s | at most one third of before |
| New run latency | branch binary idle, an entry added | `started` within 2 s |
| Rust tests | `cargo test -p relais quiet` | pass |
| Plugin tests | the plugin's test suite | pass |
| Headless, real host | `claude -p` with the branch plugin, `pgrep -fl 'quiet watch'` under that session while it runs | no watcher |
| Interactive, real host | a terminal session with the branch plugin, then one quiet run | one watcher; the quiet row appears within 2 s plus the anti-flash delay |

## Non-goals

- No inotify/kqueue watch: a dependency and a platform split for a cost the
  three cuts already remove.
- No change to the entry format or to amont's writers.

## Code review

- relais: backend, lang:rust, lang:typescript (unix, tui left out: no command-line output, flag or protocol line changes)

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,lang:typescript,tui,unix body-sha=4aa2f8c8de8f -->
