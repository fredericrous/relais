---
status: done
branch: prog/fleet-orchestrator/t23-orchestrator-stop-start
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t23-orchestrator-stop-start
plan-id: p-01M95AZC5455SKVKEBMAYJYMT7
---
# `relais orchestrator stop|start` and a daily spend ceiling that trips stop

## Review panel

👉 **Decide:** none. Approve if a lower-bound ceiling (USD 25 a UTC day, set by env) is an acceptable first cut.
📍 relais · 3 modules and 1 subcommand · next: implement and land. Panel: backend, rust, architect, po, tui, unix (sonnet).
**Changed by review:** one lock for stop, start and trip; start no longer re-trips on spend it allowed; the stop event is stated.
**Verdicts:** 6 approve-with-changes (round 1); 6 approve-with-changes (round 2); backend final approve-with-changes. Medium and low carried into implementation.

## Picture

```
 orchestrator stop | start     programme watch --end-dead --resume
 (cli/orchestrator.rs)         (the tick, every 60 s)
        |                               |
        v  writes / removes             v  1. ceiling: today's launch
 <state>/orchestrator/stop.json <-----     spend over limit? then stop
        ^                                  and event
        |  stopped() gate               2. resume a dead driver only
        +-- programme launch (exit 3)     when not stopped
                                       3. free claims (never gated)
 <state>/orchestrator/events.jsonl <-- one line per stop or trip
```

The stop file and the events file sit in the state directory; the tick and
`launch` read the first, and t19 reads the second.

## Outcome

The person halts every tick-driven session start and resume with one command,
and a daily spend ceiling halts them for her. A trip is visible in three
places: two stderr lines from the tick, the `start` output, and one line in
`events.jsonl`. Until t19 ships, nothing pages. A trip stops new starts and
resumes only; running sessions continue. `start` prints the last `spend.json`
spend, its `complete` flag and its age, with `ceiling may undercount` when the
flag is false, so a person lifting a stop sees whether the ceiling was blind.

## Context

Ticket t23 of the fleet-orchestrator programme, after t04's revised
Resolution: the kill switch the tick reads before any session start or resume,
plus a daily spend ceiling for what the tick starts. Ticket sessions are
`claude -p` processes, so their cost is not a relais run: it reaches the
ledger only as `orchestration_usage` rows, written by importing a session's
transcripts (`relais usage import`, `relais report`).

## Behaviour

- **Files and writes.** Everything lives under `<state_dir>/orchestrator/`
  (`state_dir` from `greenlift_core::paths`, `RELAIS_STATE_DIR` relocates it).
  The directory is created mode 0700; `stop.json`, `lifted.json` and
  `spend.json` are written with `greenlift_core::fsutil::write_atomic_with_mode`
  at mode 0600, as `programme/launch/record.rs` does.
- **Lock.** `stop`, `start` and a ceiling trip take one exclusive lock on
  `<state_dir>/orchestrator/lock`, through `LockFile::try_acquire_private` (the
  primitive under the claim store's lock, not `ClaimStore::lock`), waiting at
  most 5 s. On timeout `stop` and `start` exit 1 with a stderr message, and a
  tick skips its trip check with one stderr line and goes on. Import and spend
  run outside the lock; only the re-read of `stop.json`, the event append and
  the stop write run under it. A trip re-reads `stop.json` under the lock: a
  stop already present (a person's, or an earlier trip) is left alone and no
  event is written.
- **Stop file.** `stop.json`: `source` (`person` or `ceiling`), `reason`, `at`
  (UTC RFC 3339), `day` (UTC `YYYY-MM-DD`), and for a ceiling trip
  `spend_micros` and `ceiling_micros`. A present file that cannot be parsed is
  a stop with source `unreadable`: the resume gate fails closed, and the reason
  reads `stop file unreadable: <path>; fix or remove with: relais orchestrator
  start`. `start` removes an unparseable file.
- **Commands.** `relais orchestrator stop [--reason <text>]` writes source
  `person`. Under the lock and before it writes `stop.json`, it appends a
  `kill_switch_tripped` event (source `person`), the same order as a trip.
  Output: `orchestrator stopped (person): <reason>. Lift with: relais
  orchestrator start` on stdout. A repeat `stop` keeps the first reason,
  appends no event, and prints `already stopped (<source>)`. `relais
  orchestrator start [--ceiling-micros <n>]` writes `lifted.json` first, then
  removes `stop.json`. Output `orchestrator started (lifted <source> stop from
  <at>)`, or `not stopped`, then `last spend USD x.xx (complete: <bool>, age
  <n>s)` from `spend.json`, with `ceiling may undercount` when the flag is
  false. Exit codes: 0 on success and when already in the requested state; 2
  on a usage error; 1 on an I/O or HOME error, message on stderr. Neither
  command prompts, and neither touches a running session or a claim.
- **Lift record.** `lifted.json`: `{day, spend_micros, ceiling_micros?}`. It
  is read only when its `day` is today. It suppresses a ceiling re-trip until
  spend passes `spend_micros`. `spend_micros` is the larger of the lifted
  ceiling stop's own `spend_micros` and today's `spend.json` spend; when
  `spend.json` is missing or not from today, `start` imports and sums the
  spend once itself, so a lift never records 0 and the first tick after it
  cannot re-trip on spend it already allowed. `--ceiling-micros <n>` also sets the day's limit
  to `n` for the rest of that UTC day, so a person lifting near the limit is
  not tripped again by one cent.
- **Gate.** `programme::orchestrator::stopped(state_dir)` returns the stop or
  `None`. Callers: (1) `programme watch --resume` skips the resume of a dead
  driver when stopped and still frees its claim under `--end-dead` (claim
  freeing is bookkeeping). The tick prints one summary line per tick:
  `skipped N dead driver(s): orchestrator stopped (<source>); lift with:
  relais orchestrator start`, naming sessions only the first time. (2)
  `programme launch` refuses before it hands the claim on: exit 3, stderr
  `orchestrator stopped (<source>): <reason>` then `lift with: relais
  orchestrator start`; nothing started. `wait` and running sessions are not
  gated.
- **Ceiling limit.** `RELAIS_ORCHESTRATOR_DAILY_CEILING_MICROS`, default
  25,000,000 (USD 25 a UTC day). An unparsable value prints one stderr warning
  naming the variable and uses the default; it is never a trip. The day is the
  UTC day.
- **Ceiling spend.** Each acting `programme watch` (`--end-dead` or
  `--resume`), before any resume: for every launch record in the launches
  directory (live, or started in the last two days), import its transcripts
  (`import_session`, idempotent), then sum `orchestration_usage.cost_micros`
  over those session ids with `at` today. The sum is a new optional
  session-id filter on `orchestration_spend_since`, not a second loop. The
  result is written to `spend.json` `{day, spend_micros, complete, at}` on every
  tick. `start` reads it, and imports and sums once (in `cli/orchestrator.rs`,
  through the tick's function) only when it is missing or not from today.
  A row with no cost adds nothing, with a stderr line when completeness is not
  complete: the same lower bound the runner's `per_day_micros` takes. A check
  slower than 1 s prints `checking daily spend...`.
- **Trip.** When spend is above the limit and no stop is present (checked under
  the lock), the tick: (1) appends the event; (2) writes `stop.json` with source
  `ceiling` and reason `daily spend USD x.xx passed the USD y.yy ceiling`;
  (3) prints one stderr line with the spend, the limit and `relais orchestrator
  start`. After `start`, the ceiling trips again only when spend passes the
  lift's `spend_micros`. A ceiling stop from an earlier `day` stays in place
  until a person runs `start`: the tick reports it and does not clear it.
- **Events.** `<state_dir>/orchestrator/events.jsonl`, one object per line:
  `{"at","kind":"kill_switch_tripped","source":"person|ceiling","reason"}`,
  serialized by serde_json (newlines escaped), `reason` truncated so a line
  stays under 512 bytes, written in one `write_all` to an `O_APPEND` handle.
  Appended before `stop.json` is written. A crash between the two leaves an
  event with no stop; the next tick re-trips and appends again. That is
  at-least-once, accepted. This is the at-once event t19 reads.
- **Unreadable ceiling input** (ledger missing, transcript unreadable) is one
  stderr line naming the file and the cause, and no trip; the tick goes on.

## Files

- `crates/relais/src/programme/orchestrator.rs` (new): stop, lift and spend
  records, the lock, events, a pure ceiling decision that takes spend as input,
  and `stopped()`. No import and no ledger access.
- `crates/relais/src/programme/mod.rs`: `pub mod orchestrator`.
- `crates/relais/src/ledger/sessions.rs`: an optional session-id filter on
  `orchestration_spend_since`.
- `crates/relais/src/cli/orchestrator.rs` (new): `stop` and `start`.
- `crates/relais/src/cli/mod.rs`: the `Orchestrator` subcommand.
- `crates/relais/src/cli/programme/watch.rs`: the ceiling check (import and
  query, then the pure decision) before the acts; the resume gate in
  `ActionCtx::act`.
- `crates/relais/src/cli/programme/launch.rs`: the refusal, exit 5.
- `claude-plugin/skills/programme/SKILL.md`: launch exit 3 and the resume skip
  line, in the exit tables.
- `docs/SPEC.md`: the stop file, the ceiling and its lower bound, one short
  section.
- `features/` entry for the new subcommand, if the surface test requires one.
- `changes/` fragment (`amont changelog new`).

## Coordination

Ticket t13 (`relais-wt-t13-pause`, in flight) edits `programme/watch/resume.rs`
and `cli/programme/watch.rs` too. This change adds its own function and its own
lines beside t13's skip check, and rebases on t13 when it lands.

## Verification

1. Unit: stop, lift and spend round trips; a corrupt `stop.json` reads as an
   `unreadable` stop; the pure ceiling decision at, below and above the limit;
   a lift suppresses re-trip at the same spend and allows it above; an invalid
   env value falls back to the default with a warning; a `None`-cost row adds
   nothing and sets `complete` false.
2. Integration (`crates/relais/tests/programme_watch.rs` fakes, state dir from
   `RELAIS_STATE_DIR`): a fake dead driver with the stop file present is not
   resumed and its claim is freed under `--end-dead`; `orchestrator start`,
   then one tick, resumes it.
3. Integration: a launch record for a scratch session, an
   `orchestration_usage` row dated today with cost above a limit set by the env
   var; one `programme watch --end-dead`: `stop.json` has source `ceiling` and
   the reason, `events.jsonl` has one `kill_switch_tripped` line, and the tick
   prints its stderr line. Two more ticks add no event.
4. Integration: `start` after that trip, then a tick, does not re-trip; more
   spend does re-trip, with one more event.
5. Integration: with a stop present, `programme launch` exits 3 with the two
   stderr lines and starts no session; a corrupt `stop.json` skips the resume;
   a missing ledger prints one stderr line, writes no stop, and the resume still
   runs; a concurrent person `stop` during a trip is not overwritten.
5b. Integration: import one recorded `claude -p` transcript through
   `import_session`; assert nonzero `cost_micros` reaches the ceiling sum and
   trips a low limit. This is the check that real session spend reaches the
   ceiling at all.
6. Grep every session-start site in `crates/relais` and list each as gated or
   deliberately not gated in the PR body.
7. `cargo test -p relais` and `make check` (or the repo's gate) before the push.

## Non-goals

- No `relais orchestrator status` and no digest: t19 owns paging and the daily
  digest, and reads the events file.
- No gate on running sessions, on `wait`, or on claim freeing.
- No change to `machine.toml` or to the runner's own `per_day_micros`.
- Accepted limit: `orchestrator start` is not guarded against an orchestrated
  session running it; a person-only guard is a follow-up.
- Accepted limit: the ceiling is a lower bound. A failed import, or spend by a
  session before its launch record's two-day window, is not counted; SPEC says so.

## Code review
- relais: backend, lang:rust, unix, tui, architect

## Decision log

- 2026-12-06: the launch refusal exits 3 (`Blocked`: refused, nothing ran),
  not the 5 this plan first named. The exit table in `cli/outcome.rs` is
  one-to-one and 5 is `BudgetExhausted`. The skill's driver already stops on a
  bare 3 and reports its stderr, which is the right reading of a kill switch.

## Review follow-up (F4b)

After review: `start` lifts on a recorded spend when measuring fails; a failed import or unreadable launch record is skipped and marks the spend incomplete; a trip names the lift's limit in force. Not done, filed as follow-ups: a `checking daily spend...` line, a second trip-with-real-transcript integration test (5b), a `cli/spend.rs` split, one query function for both spend filters.

## Handoff

2026-12-06 mid-phase at about 60k: the implementation is written, not built.
Status update: `cargo build -p relais` finished (exit 0, 9 min) before the
last two compile fixes (`CliError` import, `.json` extension test); the
unit tests are queued in the slot queue (`/tmp/t23-test.log`) and have not
run yet. Uncommitted in this worktree: `crates/relais/src/programme/orchestrator.rs`
(new, with unit tests), `crates/relais/src/cli/orchestrator.rs` (new),
`crates/relais/src/cli/mod.rs`, `cli/programme/watch.rs` (tick ceiling step,
resume gate, skip summary), `cli/programme/launch.rs` (refusal),
`ledger/sessions.rs` (`orchestration_spend_for_sessions_since`),
`programme/mod.rs`, `claude-plugin/skills/programme/SKILL.md`, `docs/SPEC.md`
and `changes/orchestrator-stop-start.md`. Not yet done: a compile of the final code,
the unit tests, the integration cases in the Verification section, and the PR.
Next action: `greengate slot run -- cargo test -p relais --lib orchestrator`,
fix what it reports, then the integration cases. Before the push, the plan's Review panel and body-sha need a
check: the body was reviewed at `cbec9400cd52` and has not changed since.

<!-- panel: repos=relais adds=cli,contract reviewers=backend,lang:rust,architect,po,tui,unix body-sha=cbec9400cd52 -->
