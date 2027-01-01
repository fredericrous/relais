---
status: done
branch: prog/fleet-orchestrator/busy-cable-a-second-signal-during-reap-s-launches-probe-can
repos: [greenlift]
adrs: []
ticket: relais:fleet-orchestrator/busy-cable-a-second-signal-during-reap-s-launches-probe-can
plan-id: p-01MB92M9GG1GXQY0EMG29568KH
---
# Second signal guards reap's launches probe

## Review panel

📍 greenlift · 1 phase · 534 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 4 approve; codex approve-with-changes, 1 medium carried; words 489 → 534 (×1.09).
👉 **Decide:** none, approved with the programme.
**Changed by review:** drive tick covered; missed-window assert; partial-report line asserted.
📄 Full reviews: [sidecar](2027-01-01-second-signal-guards-launches-probe.reviews.md)

## Picture

```
reap, probe running:
  1st Ctrl-C ─▶ probe killed, its git gets SIGTERM ─ 500 ms ─▶ SIGKILL
  2nd Ctrl-C, inside the 500 ms:
    today: greenlift dies ─▶ git runs on
    after: recorded ─▶ SIGKILL still happens ─▶ exit 130
```

The picture shows a second Ctrl-C during `programme reap`'s launches probe,
today and after.

## Goal
A person or supervisor who signals `programme reap` twice while it runs its
`programme launches` probe no longer gets back a dead greenlift with a process
of that probe still running. This is ticket busy-cable of the
fleet-orchestrator map, from ample-magnet's leftovers.

## Non-goals
- The first signal's handling: it still kills the probe's session as today.
- The 500 ms grace between SIGTERM and SIGKILL in `session_kill`: a second
  signal does not shorten it.
- The drive's probes (`run_bounded` in `cli/programme/drive.rs`), which use the
  same session runner with a cancel and no guard: a leftover, not changed here.
- Any printed line.

## Code review
- greenlift: backend, lang:rust, unix (tui left out: no line printed changes)

## Behaviour
- `running` in `cli/programme/reap.rs` holds an `interrupt::reading()` guard
  over its `run_session_with_timeout` call, the pipe drain included.
- A second signal of the same kind during the probe is then only recorded: the
  session kill completes and reap stops with 130 or 143, as after one signal.
- The guard drops with the probe: a later signal ends the process as before.
- The drive tick's reap runs the same probe (`reap_collect`, called from
  `cli/programme/drive/tick.rs`), so it is guarded too; the feature's Rules
  say so.
- `features/stop-a-running-command.md` names the launches probe as guarded in
  the second-signal scenarios and Rules and lists the guard site;
  `feature_map.rs` gains that row; `reading()`'s doc names the probe.

## Features
`features/stop-a-running-command.md`: the two second-signal scenarios and
their Rules change, and one Rule is added for the launches probe.

## Phases
- [x] Phase 1: guard the probe in `crates/greenlift/src/cli/programme/reap.rs`;
  doc of `reading()` in `crates/greenlift-core/src/procs.rs`; a pseudo-terminal
  test in `crates/greenlift/tests/programme_repos.rs` (harness
  `crates/greenlift/tests/pty/mod.rs`); `features/stop-a-running-command.md`;
  rows in `crates/greenlift/tests/it/feature_map.rs`; fragment
  `changes/second-signal-launches-probe.md`.
  The test runs `programme reap p` over a map with one closed ticket. Its fake
  `git` is `pty::STUCK_GIT` behind a first line that sticks only a `git` whose
  parent's command line holds `programme launches`. It types Ctrl-C, waits
  until the stuck `git` has recorded its SIGTERM (the 500 ms grace is then
  running), asserts that `git` is still alive (so a run that missed the grace
  fails instead of passing), types Ctrl-C again, and asserts greenlift ends
  with 130, that the probe's `git` is dead, and that the terminal shows
  `this report is partial, run the same command again`.

## Verification
| Check | Expected | Actual |
|---|---|---|
| the new test, 20 times, with the guard removed | fails every time (the `git` is left running) | macOS: 20 of 20 failed, "no end of the git after 5s" |
| the new test, 20 times, with the guard | 20 pass | macOS: 20 of 20 passed; Linux not run |
| the whole `programme_repos` file, 5 times, load 17 to 37 | 5 pass | 5 of 5 passed |

Tests and gates run on this tree (macOS): `programme_repos` 39 passed,
`--test it feature_map` 3 passed, `make lint-windows`, fmt and clippy passed.

## Decision log
- 2027-01-01: the guard is one line at the probe's call site, not a new
  `procs` helper: this is the one session-runner caller the ticket names
  (decided-by: agent (ADR-0080)).
- 2027-01-01: relais run-664050ab2fb34-16f2f ended budget_exhausted during
  `pre-commit-cargo-test` (no check had failed). Its candidate was applied by
  hand and checked as above. The ticket is held by the driver's rule; what is
  left is the implementation review, the push gates, the PR and the merge.

## Implementation review
- implementation-review (opus): approve-with-changes; phase ticked, suite rows moved, Features section added; 98k, 77 s.
- backend: approve-with-changes; full suite run 5 times under load; deliberate: `run_bounded` stays a leftover; 76k, 50 s.
- lang:rust: approve; 52k, 22 s. unix: approve; 69k, 49 s.

<!-- panel: repos=greenlift adds= reviewers=backend,lang:rust,tui,unix body-sha=6bd89629558d -->
