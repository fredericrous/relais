---
status: done
branch: prog/follow-ups/f213-tick-heartbeat-stale-warning
repos: [relais]
ticket: relais:follow-ups/f213-tick-heartbeat-stale-warning
plan-id: p-01MA2DWEXB28RQPY79ZHA9JNR8
---
# A dead tick is reported by `relais doctor`

## Review panel

👉 **Decide:** none — approve if a doctor-only warning on a 5 min stale heartbeat is enough.
📍 relais · 3 phases · next: Phase 1. Panel: backend, rust, unix, tui, architect, po (sonnet).
**Changed by review:** heartbeat also touched at tick start and end; missing heartbeat warns; two-line 62-column detail.
**Verdicts:** 7 approve-with-changes; round-2 findings carried into implementation (panic guard, module path, watch_dir, stop acceptance).

## Picture

```
tick loop --touches--> watch/last-tick
                            ^ mtime
                        relais doctor
   stop or no map -> ok
   older than 5 min -> warn + restart
```

The tick loop touches `last-tick`; doctor reads its age and warns past 5 min.

## Goal

A tick loop that died unnoticed cost 3.5 h on 2026-12-16. `relais doctor`
reports a stale heartbeat and names the command that restarts the tick.

## Decisions

1. Surface: `relais doctor` only (read on demand; no `show` output).
2. Stale: `last-tick` older than 5 min, one named const in `heartbeat.rs`
   tied to the 60 s tick interval. A mtime in the future counts as fresh.
3. The `tick` finding always prints a line. Ok with a reason when
   `relais orchestrator stop` is in force, when no map is eligible for the
   drive, or when the heartbeat is fresh. Warn when stale, and warn
   `tick never ran` when it is missing while a map is driving. The driving
   check runs only once the heartbeat is stale or missing and no stop holds.
4. `programme notify` does not page it: a dead tick cannot page.
5. The existing mid-pass touch (`watch.rs:337`) stays. `programme tick` also
   touches at its start and when it completes, whatever the exit code, never
   on `--dry-run`. A hang, SIGTERM or SIGKILL touches nothing and reads
   stale: that is the signal. A tick that errors every minute still looks
   alive; that is accepted, this check finds a dead tick, not a failing one.
6. Doctor's exit code is unchanged by the warn.

## Non-goals

No paging, no auto-restart, no `show` output. Limit: nothing prompts a person
to run `doctor`; a proactive signal is a later follow-up.

## Phases

### Phase 1: heartbeat module

`crates/greenlift-programme/src/programme/heartbeat.rs`: pure `stale(watch_dir, now, driving)` built on the existing `last_tick_path`, returning the age when stale (via `duration_since(..).ok()`), the `touch` helper, and the `RESTART` command text. The `resume.rs:62` doc comment is updated.

### Phase 2: tick writes it

`crates/relais/src/cli/programme/drive.rs`: `tick_command` touches at entry and through a drop guard when the pass completes, only when not `--dry-run`. `crates/relais/src/cli/programme/watch.rs` uses the shared touch.

### Phase 3: doctor reports it

`crates/relais/src/doctor/mod.rs`: a `tick` finding. A `pub(crate)` wrapper over `eligible()` in `drive.rs` answers "driving". The warn detail is two lines: the humanised age and cause, then the bare `RESTART` command, each at most 62 columns.

### Tests

10 min old + driving + no stop warns, names the age and `RESTART`; the stop, no driving map and a fresh heartbeat give an ok line with the reason; missing + driving warns; exactly 5 min and a future mtime do not warn; a dry run does not touch; a completed non-zero pass touches; `RESTART` parses with the real CLI parser; the JSON finding carries it; lines fit 62 columns.

### Acceptance

With `last-tick` 10 min old, an eligible map and no stop, `relais doctor` prints a `tick` warning with the age and the restart command; after one `relais programme tick` it prints ok.

## Code review

- relais: backend, lang:rust (unix, tui, architect left out: one doctor line, no new command or contract)

## Outcome

Verification (observed before the push):

- Unit: `heartbeat` 4 tests (bound, future mtime, humanised age, panic guard) and `doctor::tick` 4 tests (stale, stop, no map, fresh reads no maps, missing, unreadable maps) pass; clippy clean.
- Piloted `relais doctor` on a state dir whose `last-tick` is 8h 46m old, `RELAIS_PROGRAMME_ROOT` at `~/Developer/Perso`: `! tick  stale: no tick for 8h 46m; the drive is stalled` then `restart: ~/.local/bin/relais-tick-loop`. After `relais orchestrator stop` on that dir: `✓ tick  stopped by relais orchestrator stop; none expected`.
- The Acceptance's second half (ok after one real `relais programme tick`) was not run: a tick acts on the live maps. The ok path is the unit test for a fresh heartbeat plus the stop pilot above; `--dry-run` skips the touch.
- Deviations: `RESTART` is a script path, so the "parses with the CLI parser" test is dropped. `tick_command` has no integration test (the guard is unit-tested; the `--dry-run` skip is one condition). The JSON finding carries the same `detail` string. No `features/set-up-relais.md` delta (advisory drift). A pass longer than 5 min reads stale while it runs (documented in `heartbeat.rs`).

## Implementation review

- implementation-review: approve-with-changes; 9 findings, 5 blocking fixed (exhaustive match, `Option<&Stop>`, same-line reasons, one `programme_root`, verification recorded); tests partly deviated above.
- code-review backend: approve-with-changes; `Driving::Unknown` added; integration test and feature delta carried.
- code-review lang:rust: approve-with-changes; exhaustive match and `Unknown` fixed; `touch` stays best effort, `RESTART` stays beside the module.
- Delta: implementation-review approve-with-changes (two plan-text fixes, done); backend and lang:rust approve.

<!-- panel: repos=relais reviewers=backend,lang:rust,unix,tui,architect,po body-sha=9e70529fc5de -->
