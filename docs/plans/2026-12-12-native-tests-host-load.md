---
status: done
branch: prog/follow-ups/f92-native-tests-fail-under-host-load
repos: [relais]
ticket: relais:follow-ups/f92-native-tests-fail-under-host-load
plan-id: p-01M9NH1HHXFC1JJE3M3X9R8X79
---
# Native runner tests tolerate host load

## Review panel

👉 **Decide:** none — approve if a run-over flag beats a timer for ending the scripted plugin's loop.
📍 relais · 1 phase · 1 PR · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** the loop ends on a drop-guard flag, not a wire close; regression test; 30 s spawn bounds.
**Verdicts:** 2 approve, 2 approve-with-changes; 8 carried (load recipe, wait_for message, trap wording); words 233 → 492.

## Picture

```
Phase 1: backend --lines--> [wire] --> run_plugin loop
 before: done, 300 ms grace, loop ends, later write fails
 after:  run thread's last write, sets `over`, loop drains the queue, ends
```

The picture shows when the scripted plugin stops reading the wire: on the run's `over` flag, not on a timer or on sender drops.

## Phases

### Phase 1: event waits

- In `crates/relais/src/runner/tests/native.rs`: end the `run_plugin` loop on the run thread's `over` flag and then drain the queue (no grace timer), add the regression test for a line arriving more than 300 ms after `done`, and raise the failure-only bounds.

## Goal

`crates/relais/src/runner/tests/native.rs` (`runner::tests::native`) failed twice under host load ~40-63, once with
`sending on a closed channel` (`a_failure_before_the_publication_leaves_no_selectable_candidate_on_either_path`).
The same tests pass alone. Make each fixed time limit in the module an event
wait, or a bound that only a failure reaches.

## Approach

- The scripted plugin (`run_plugin`) stops reading 300 ms after the `done`
  line. A backend write later than that (a loaded host) finds the channel
  closed. The wire closing is not the signal: a worker thread may hold a
  sender past the run (measured: waiting for it made six tests wait 30 s).
  The run's thread sets an `over` flag after its last write; the loop then
  drains the queue and ends. No timer is involved. The flag is set by a drop
  guard, so a panic or early return in the run still ends the loop. A write
  after the drain (a worker thread past the run) is dropped on purpose: no
  test asserts on it.
- `wait_for` (10 s) is a failure bound, not part of the behaviour under test:
  raised to 60 s, its comment saying it is a failure-only bound.
- `timed_out_run_settling` gives the spawn answer 2 s, and `waits()` 5 s. The
  scripted plugin answers a spawn from its own thread, so both are failure
  bounds: raised to 30 s. The `elapsed < 30 s` assertions are
  failure bounds already and stay. `max_wall_seconds = 3` is the behaviour
  under test and stays.

## Verification

- A deterministic regression test: `run_plugin` fed `done`, then a line more than 300 ms later, records that line. It fails on a 300 ms grace.
- `cargo test -p relais runner::tests::native` on an idle host: every test passes and none takes near 30 s.
- The same command with the host loaded by 48 busy processes on 12 cores (`uptime` load >= 40), three runs in a row, all passing; the load generators run in their own process group, a `trap 'kill 0' EXIT INT TERM` stops them, and the test command is not piped.

## Implementation review

- implementation-review: approve-with-changes. Fixed: `wait_for` panics at the caller's line; the idle-run gap is stated in the Resolution (the shared host never idles). `tests.no-real-waits` on the 500 ms test: fine, the grace is the property under test.
- code-review lang:rust: approve-with-changes. Fixed: a 300 s bound on the loop (`reliability.every-wait-is-bounded`), a comment on `Err(_)`. Deliberate: the long `std::sync::atomic` paths match the module's style.

## Non-goals

- Tests that set a short `spawn` or `hello_lapse` on purpose (600 ms, 1 s,
  400 ms) keep them: the time is what they test.

## Code review

- relais: lang:rust (backend left out: no behaviour change; tests only)

## Full reviews (reference)

- backend: round 1 approve-with-changes, round 2 approve. Picture contradicted the mechanism: fixed.
- lang:rust: round 1 approve-with-changes, round 2 approve.
- tui: approve-with-changes (low): `wait_for` panic text, a copyable load command, "no timer" wording. Carried into implementation.
- unix: approve-with-changes: load script must kill only its own pids and keep cargo's exit status; Release/Acquire named. Carried into implementation.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=61621bb6dc85 -->
