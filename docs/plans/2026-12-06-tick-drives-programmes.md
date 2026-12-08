---
status: done
branch: prog/fleet-orchestrator/t27-tick-drives-programmes
repos: [relais]
adrs: [ADR-0097]
ticket: relais:fleet-orchestrator/t27-tick-drives-programmes
plan-id: p-01M968BC50KJXR65V43WZFHFDJ
---
# The tick drives programmes

## Review panel

👉 **Decide:** none — approve if one `drive` pass plus a model run per event replaces the driver session.
📍 relais · 3 phases · 3 steps for you · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** a `programme tick` command wires launchd; the event key is written `pending` before the spawn; `--dry-run` and an order for the person's steps.
**Verdicts:** 4 approve-with-changes; 9 medium or low carried into implementation; words 716 → 1290 (×1.8, additions fix blockers); remove 0, merge 0.
📄 Full reviews: [2026-12-06-tick-drives-programmes.reviews.md](2026-12-06-tick-drives-programmes.reviews.md)

## Picture

```
launchd tick -> watch --all -> drive <slug> (flock, one pass)
   launches -> events | frontier -> capacity -> claim -> launch
   event -> one `claude -p` (small: DONE; large: HELD, ended, drained)
```

The tick runs one pass per map and starts a model only on an event.

## Goal

Move the programme skill's drive loop (steps 0 to 3, 5 to 7: adopt, watch,
frontier, capacity, claim, launch, exit codes, stop) out of a model reading
prose and into `relais programme drive <slug> --dir <dir>`: one pass under a
per-programme drive lock. The launchd tick runs it over every eligible map in
t04's order. A model runs only on an event, as one fresh `claude -p` with the
ticket file and the event as its whole context.

## Non-goals

- Paging a held ticket (t19): the pass appends a `ticket_held` line to
  `<state>/orchestrator/events.jsonl`, the seam t23 made, and pages nothing.
- The "headless session found waiting" event (t21 is open): not built.
- The cluster, a second host, the daily digest.
- Changing the claim store, `capacity`, `frontier` or `watch` behaviour.

## Code review

- relais: backend, lang:rust, unix (tui left out: no screen changes)

## Behaviour

- `relais programme launch --detach` (reuses `Launcher::detached`, no second
  spawn path): starts the session, writes its record with the pid, prints
  `started <session> (log: <path>)` and returns 0 without waiting or releasing
  the claim. The child has its own session, stdin /dev/null, its output in a
  per-session log and no inherited lock fd. Without the flag nothing changes.
- `relais programme drive <slug>|--all [--dir D] [--no-fetch] [--dry-run] [--json]`
  (`--dry-run` prints the action lines, starts nothing, writes no state), one
  pass (`--all`: every eligible map, in t04's order). Exit 0 for a pass or a
  refusal, 1 for a pass error, 2 for usage. Stdout: one line per action
  (`claimed t03`, `launched t03 <session>`, `event done t02 -> small <session>`,
  `held t05`), then `pass: N launched, N events, N held`, or `idle: <reason>`;
  under `--all` every line is prefixed `<repo>/<slug>: ` and `--json` prints one list, one object per map; for one slug `--json` prints one object and nothing else. A closed stdout (EPIPE) is ignored: the pass finishes and writes pass.log, never aborting between a claim and its launch. On SIGINT or SIGTERM the pass starts nothing new, releases its own pass-session claims and exits 130 or 143. Diagnostics go to stderr; each
  pass appends one line (counts, refusal) to `<state>/drive/<repo>-<slug>/pass.log`.
  1. Refuses (exit 0, nothing started, `idle: <reason>` on stdout, the next
     command on stderr, `{"result":"skipped","reason":...}` under `--json`) when the stop
     file is present, the map status is not approved or standing (a legacy map
     with no block stays a hand drive), the map is paused, the source is the
     working tree, or another pass holds the drive lock (non-blocking flock on
     `<state>/drive/<repo>-<slug>.lock`, separate from the claim store's lock,
     close-on-exec; a test shows a second pass gets it while a started child
     lives).
  2. Reads the launch records (as `launches --prune`). For each launch that is
     no longer running: releases its leftover claim; a `done` report, a `held`
     report or an `ended` launch with an open ticket becomes one event, keyed
     by the launch's session id, handled at most once. A claim whose launch
     failed to start is released at once, and at the end of the pass a claim
     held under the pass's own session id with no launch record is released.
  3. Reads the frontier, asks `capacity --ready n`, claims each ticket the
     capacity allows (skipping any ticket with an unfinished event run) under a fresh pass session id and launches it with
     `--detach`. A pass that finds no free slot does nothing.
  4. When nothing is running, ready or evented and the map is not standing, a
     `drained` event keyed by the open and closed ticket sets.
  5. Starts at most one model run per event, detached, through `Launcher`:
     DONE → small model (`haiku`), HELD, ended or drained → larger (`opus`);
     overridable by `RELAIS_DRIVE_SMALL_MODEL` and `RELAIS_DRIVE_LARGE_MODEL`
     (validated at the start of a pass, a bad value exits 2 naming the
     variable). The brief is the ticket file, the event and the instructions;
     the run reads no stdin. State is `<state>/drive/<repo>-<slug>/events.json`
     (key → session, started): the key is written atomically (temp file and
     rename), with a pre-allocated session id and state `pending`, under the
     drive lock before the spawn, and completed after. A failed spawn clears
     it so the next tick retries. A `pending` key whose session has a launch
     record or a live pid counts as started; one with neither is cleared and
     retried (test: seed `pending` by hand, one pass, exactly one run). Any
     other key starts nothing. At most 3 model runs per pass and 20 per day per
     map (one tick a minute; a map's worst case is 20 opus runs a day). A
     started run older than 6 hours is reported once per key in `pass.log`.
  6. A ticket whose event run was started and which is still open and held is
     appended once as `ticket_held` to `events.jsonl`, keyed by ticket and
     event key, with an `emitted` flag in its `events.json` entry set after the append.
- `relais programme tick` runs `watch --all --end-dead --resume`, then `drive
  --all` even if watch failed; each map is independent (`watch` and `drive` are called as functions; a failing watch still runs drive and exits non-zero), errors are collected,
  the exit is non-zero if any failed. `watch` itself never starts a session.
  The launchd job (`install/watcher.rs`, `WATCH_ARGS` becomes `TICK_ARGS`, with its plist test, and `cli/install.rs`) runs
  `tick` instead; an installed plist is rewritten by `relais install --watcher
  --write`.
- The skill's Drive section becomes "run `relais programme drive <slug>`" plus
  what a person sees; the `### The ticket protocol` heading and body stay
  verbatim (`launch` builds the brief from it).

## Verification

Checks, input → expected: stop file present → exit 0, zero launches; the same DONE launch over two passes → one model run; a crash between the event key and the spawn → one run on the next tick; a started child alive → a second pass takes the lock and starts nothing new; a pass with a failed launch → no leftover claim.

Unit tests of the pure decision functions (eligibility, event keys, ordering,
model choice, brief). A test with a fake `claude` on PATH for `launch
--detach` and one drive pass: four tickets with one blocked launch the three
ready ones, the stop file and a pause start nothing, a second pass with a held
lock does nothing, a DONE and an ended launch each produce one model run once.
A live pass on a scratch programme with a fake `claude` for the proof.

## Phases

- [x] Phase 1 — detached start: `crates/relais/src/cli/programme/launch.rs`, `crates/relais/src/cli/mod.rs`
- [x] Phase 2 — the drive pass and its events: `crates/relais/src/programme/drive.rs`, `crates/relais/src/programme/mod.rs`, `crates/relais/src/cli/programme/drive.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/mod.rs`, `crates/relais/tests/programme_drive.rs`
- [x] Phase 3 — tick wiring and the skill: `crates/relais/src/cli/programme/tick.rs`, `crates/relais/src/install/watcher.rs`, `crates/relais/src/cli/install.rs`, `claude-plugin/skills/programme/SKILL.md`, `changes/tick-drives-programmes.md`

Rollback: the stop file halts the tick; reverting phase 3 and running
`relais install --watcher --write` restores the old plist.

## Record

- Phases 1 to 3 landed in one PR, as the round 2 review allowed. Phase 3's
  `tick` lives in `cli/programme/drive.rs` beside `drive`, not a `tick.rs`.
- Implementation-review delta (2026-12-06) and its fixes (2026-12-08):
  SIGINT/SIGTERM are deferred (`greenlift_core::procs::interrupt`), the pass
  finishes its step, releases the claims it holds with no session, and exits
  130 or 143. Its child commands run in their own process group, so a Ctrl-C
  reaches only the pass. Every discarded error is reported on stdout and
  stderr, `pass_log` returns `io::Result`, and a failed pass keeps its report.
  Launch, frontier and capacity rows are typed, and `ModelError` replaces the
  `String` error.
- Found by the live proof and fixed: a `DONE` is folded even once its ticket
  reads closed (a real session merges its own closure first), and the
  session's final answer rides in the brief, so its follow-ups reach the fold.
  A closed ticket's launch record is kept 3 days, and the tick's model runs are
  summed, so the spend ceiling counts both. The ceiling no longer reads result
  files as launch records, which had made every day's sum incomplete. The
  drained key is kept past the 7-day sweep.
- F4b round 1 on the rebased tree (2026-12-08): implementation-review,
  backend, lang:rust and unix, all approve-with-changes. Fixed in this PR:
  - an event stays on record while its launch is listed, so a held ticket's
    run no longer fires again each week;
  - a ticket is left to an event only for its newest launch: a launch made
    by hand starts it again;
  - a failed model run (error result, no result, non-zero exit) is retried up
    to 3 attempts, then reported once and exits 1;
  - a `pending` key counts as started only on proof of execution (an exit, a
    non-empty result, or its id in a process's argv);
  - the brief makes each run work in its own worktree;
  - `events.jsonl` gets one `write_all` per line;
  - a failed launch, an unreadable map and a broken repository are named on
    stderr and exit 1;
  - a bad `RELAIS_DRIVE_*_MODEL` is checked before any pass and exits 2 (a
    usage error, not a refusal: the Behaviour's "refuses" now reads so);
  - `--all` lines name `<repo>/<slug>`;
  - signals reset after the first (a second Ctrl-C kills the pass; a child
    step in its own process group runs on) and an ignored signal stays
    ignored;
  - `tick` defers signals before its watch, skips the drive when a signal
    came, and under `--dry-run` skips the watch;
  - routine skips under `--all` stay off stderr (launchd.err);
  - `relais install --watcher` writes `RELAIS_PROGRAMME_ROOT` into the plist
    (launchd starts the tick in `/`);
  - due dates are parsed as dates.
- Not taken, with why:
  - the step name in each `io_error` label: the error text already names the
    command;
  - a separate test binary for the signal test: no other test in
    greenlift-core signals itself;
  - dropping `#[serde(default)]` on `claim_held`: `launches` has always
    written it;
  - a test for the per-pass and per-day caps: they are covered by the unit
    test of `runs_in_day`, and a pass test would need 4 simultaneous events.
  Carried as a follow-up: when the watch fails before its ceiling step,
  `drive` still runs (the stop file is still read).
- Verification after round 1: `cargo test -p relais --test programme_drive`
  (14 passed), `--test install_watcher` (passed), `--lib programme::drive`
  (13 passed), `--bin relais -- programme::drive orchestrator install`
  (passed), `-p greenlift-core interrupt` (1 passed); clippy `-D warnings`
  clean.
- F4b delta (same day), all four approve-with-changes. Fixed:
  - the give-up report now fires for ticket events too, not only for the
    drained one (tested with three failing ticket events);
  - a started run with no end and no process counts as failed;
  - `--dry-run` never writes `failed_said`;
  - a retry keeps the failed run's session, so the daily cap and the spend
    ceiling count every attempt, and a `pending` key keeps its attempt
    count;
  - `defer` reads the old action first and leaves an ignore untouched, and
    a second call does nothing;
  - `tick --help` says that `--dry-run` skips the watch;
  - a relative `RELAIS_PROGRAMME_ROOT` is made absolute at install.
  New tests cover the daily cap and an old event kept while its launch is
  listed. Not taken: step names in bare `io::Error` causes, and exhaustive
  arms in two matches (low, cosmetic). Carried: retries run on consecutive
  ticks with no backoff, so an outage can spend the 3 attempts in minutes.
  Verification: `--test programme_drive` 17 passed; `install_watcher`,
  `--lib programme::drive`, `--bin relais -- programme::drive orchestrator
  install`, `greenlift-core interrupt` and `it programme_skill` passed;
  clippy `-D warnings` clean.
- F4b delta 2, all four approve-with-changes. Fixed:
  - a retry whose spawn fails puts its key back as it was (tested);
  - the decision, not the key's state, says whether a run executed, so a
    `pending` run that did run and failed is counted;
  - the retention test runs a second pass;
  - `defer` records itself only once both handlers are installed;
  - `tick` prints no watch line when the watch succeeded, and reports a
    watch error even when a signal stops it;
  - `run_seen` reads the late exit directly;
  - earlier runs are stored as named `{session, started_at}` objects.
  Noted: nothing deletes a run's files under `runs/`, so a started entry
  always finds them until the 7-day sweep drops it.
- F4b delta 3: implementation-review and unix approve; backend and
  lang:rust approve-with-changes. Fixed: the `Decision` matches list every
  arm; a `pending` key whose run executed is marked started at the start of
  a pass. New tests cover that, a pending run that failed (retried), and a
  started run with no end and no process (retried, its session kept in
  `earlier`). Carried: a failed `defer` must not be retried (both callers
  return its error); a spawn that errs after its shell ran could leave an
  uncounted child (`spawn_detached` reports no pid only when the shell
  printed none). Verification: `--test programme_drive` 19 passed, `--lib
  programme::drive` passed.
- F4b delta 4: implementation-review approves; backend, lang:rust and unix
  approve-with-changes, all on one edge: a `pending` run still working was
  promoted to started, read as ended (no pid) and its ticket held. Fixed: a
  `pending` key is promoted only once its end is on disk (a parseable exit
  file or a non-empty result), which also keeps a failed process listing
  from making a phantom run. New tests: a pending run still working stays
  pending and is not held; a pending run that failed is retried with
  `attempts` 2 and its session in `earlier` (the delta 3 line above claimed
  this test before it existed). Verification: `--test programme_drive` 21
  passed, `--lib programme::drive` passed.
- F4b delta 5: implementation-review and backend approve; lang:rust and
  unix approve-with-changes, one low finding: the live-run test killed only
  `sh`, leaving its `sleep` child holding the test's output. Fixed: the
  live run blocks in the `read` builtin on a piped stdin, so no grandchild
  exists. Carried: `add_drained` counts a run under way only by its pid, so
  a pid-less pending run still working does not hold the drained event.
- Live proof, 2026-12-08, with real `claude -p` on a scratch programme
  (`/private/tmp/claude-501/t27-live`, its own state and slot directories,
  a local bare origin, hand passes of the built binary with
  `RELAIS_DRIVE_LARGE_MODEL=sonnet`). Four tickets, t4 blocked by t1:
  - pass 1 launched t1, t2 and t3;
  - pass 3 launched t4 as soon as t1's session pushed its closure, and sent
    t2 (ended with no report) and t3 (`HELD needs a secret`) to sonnet runs.
    Both held their ticket with a Handoff;
  - pass 4 folded t1's `DONE` on haiku, which found the follow-up already
    filed as t4;
  - pass 5 folded t4's `DONE` on haiku and appended `ticket_held` for t2 and
    t3 to `events.jsonl`;
  - pass 6 found the map drained, and a sonnet run pushed the closing
    `## Handoff`. Later passes were idle, and with `relais orchestrator stop`
    in force a pass started nothing.
  The proof's repository has no GitHub remote, so "the Handoff PR" was a push
  to its bare origin. Opening and merging a PR on a hosted remote is what a
  ticket session's own protocol already does every day. The proof cost USD
  1.70 across 9 sessions.

### 🧑 Your steps

- `relais orchestrator stop` (if no stop file is present) — first, so the tick starts nothing when the plist loads.
- `relais programme drive <slug> --dry-run` — first, to see what a pass would do; it starts nothing.
- `relais install --watcher --write` — the launchd job now runs `programme tick`, and an installed plist keeps the old command until rewritten.
- `relais orchestrator start` — last: the tick reads the stop file; lift it only when you want the tick to start sessions.

<!-- panel: repos=relais reviewers=backend,language,tui,unix body-sha=2e8de14f3b6e -->
