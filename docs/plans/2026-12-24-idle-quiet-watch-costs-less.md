---
status: done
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

- [x] Phase 1 — the watcher parses less and polls slower when quiet:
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
- [x] Phase 2 — a headless session starts no watcher:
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
- [x] Phase 3 — docs and release note: `docs/quiet-runs.md` (the pace and
  the headless rule) and a fragment under `changes/`, from
  `amont changelog new`.

## Verification

Bench: `/tmp/f297-bench/scripts/bench.sh` (one watcher, its own
`QUIET_ACTIVE_DIR`, 17 entries whose pid is a live `sleep`, static logs, CPU
read with `ps -o time=` after 60 s), the two binaries run one after the other
on the same host (load about 10–17).

| Check | Input | Expected | Observed |
| --- | --- | --- | --- |
| CPU, before | origin/main 332592ad01 release binary, the bench, 60 s | recorded | 0.56 s (an earlier run at lower load: 0.33 s) |
| CPU, after | branch release binary (built at the first code commit; the review refactor after it changes no behaviour), the bench, 60 s | at most one third of before | 0.14 s, 25% of before; two more interleaved pairs: 0.51 → 0.16 s (31%), 0.68 → 0.13 s (19%); 46 events, 17 `started`, as before |
| New run latency | idle watcher (5 s with nothing), an entry renamed in | `started` within 2 s | 800 ms after (366 ms before) |
| Dead run end | idle watcher, the run's pid killed with no `ended` | `ended` within 2 s | 1737 ms after (1046 ms before) |
| Rust tests | `cargo test -p relais --lib quiet` | pass | 21 passed |
| Plugin tests | `claude plugin test` in `claude-plugin/` | pass | 649 pass, 0 fail; `claude plugin validate` passed |
| Headless, real host | `claude -p --plugin-dir claude-plugin`, installed relais plugin disabled, `pgrep -P <claude pid> -f 'quiet watch'` 15 s in | no watcher | 0; control (installed plugin, same command) 1; the branch plugin was loaded (its `relais learn cycle` child) |
| Interactive, real host | Claude Code 2.1.358 in tmux, branch plugin, one prompt; then an entry for that session renamed into `~/.local/state/quiet/active` (a live writer pid appending a line every 0.5 s), later closed with `ended` | one watcher; the row within 2 s plus the anti-flash | 1 `relais quiet watch` child; the row `amont · f297probe` with its lines drawn 1436 ms after the entry appeared |

## Non-goals

- No inotify/kqueue watch: a dependency and a platform split for a cost the
  three cuts already remove.
- No change to the entry format or to amont's writers.

## Features

- `watch-quiet-runs`: `plugin:session.start` qualified (only a session that
  draws starts a watcher), `plugin:session.attach` added, two Rules added.
  `claude-plugin/hooks/register.ts` stays out of its `code`: it already
  belongs to `work-programme-tickets` and its hooks have no symbol to split by.

## Code review

- relais: backend, lang:rust, lang:typescript (unix, tui left out: no command-line output, flag or protocol line changes)

## Decision log

- 2026-12-24: Phase 2 reads `e.surface` from the `session.start` input
  (documented as `$.session.surfaces()[0]`, null for `-p` and the SDK)
  instead of calling `fx.session.surfaces()`: no extra async call, nothing
  that can throw, so `fx.ts` and the harness need no surfaces answer. An
  absent field (an engine that does not say) starts the watcher, which
  replaces the planned throwing-`surfaces()` test. The CI pin, Claude Code
  2.1.291, knows `session.attach` (checked in its binary).
- 2026-12-24: the entry cache is a field of `Runs`, which became a struct,
  instead of an `EntryCache` passed to `poll`: `poll`'s signature and its
  existing tests stay as they were.
- 2026-12-24: the pace takes a `PollActivity` enum (review round 1), and
  `watch` takes its wait from a private `step()` the tests drive.
- 2026-12-24: the size gate warns on `register.ts`'s `register` function
  (539 lines; it was over 520 before this branch); deliberate: the two
  added hooks belong beside the others, and splitting it is not this
  ticket.

## Implementation review

- implementation-review (opus): round 1 approve-with-changes, 2 blocking (flag arguments, `e`) fixed; Delta approve-with-changes, Rule wording fixed; confirming Delta: no new blocker, its plan items (status, results, Decision log, Features) closed here.
- backend (sonnet): round 1 approve-with-changes, 3 fixed (tested `step`, inode test, attach error kept); Delta approve.
- lang:rust (sonnet): round 1 approve-with-changes, 3 fixed (`Rc<Entry>`, private `Pacer`, enum); Delta: doc link to a private item fixed; confirming Delta approve.
- lang:typescript (sonnet): round 1 approve, no findings.

## Outcome

All three cuts are built. An idle watcher's CPU over 60 s fell from 0.56 s to
0.14 s on the same fixture. A headless session starts none (0 against 1),
and an interactive pane still draws a new run in 1.4 s.


<!-- panel: repos=relais adds= reviewers=backend,lang:rust,lang:typescript,tui,unix body-sha=4aa2f8c8de8f -->
