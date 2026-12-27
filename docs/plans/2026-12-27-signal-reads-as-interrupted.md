---
status: done
branch: prog/fleet-orchestrator/alpine-ridge-a-signal-reads-as-interrupted-in-driven-slugs-an
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/alpine-ridge-a-signal-reads-as-interrupted-in-driven-slugs-an
plan-id: p-01MAV01NAABMEQHAA6XHFRHGK1
---
# Signal reads as interrupted

## Review panel
👉 **Decide:** none — approve if ending the pass as interrupted is the right report.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, unix, tui (sonnet-5-6), codex.
**Changed by review:** signal now ends the branch listing; finish loop stops on a signal; tests specified.
**Verdicts:** 5 approve-with-changes; 5 carried; words 437 → 669 (×1.53), all test or correctness fixes.

## Picture

```
SIGINT/SIGTERM during the stranded reads of a map's pass

before
  standing      greenlift: s: stranded work not taken: ...: interrupted
  driven_slugs  greenlift: s: git stopped in ...: interrupted
  the pass      goes on to later steps

after
  neither line; the pass stops after read_stranded
  stdout    idle: interrupted
  stderr    skipped: interrupted      (hand pass of one map)
  pass.log  skipped: interrupted ...
```

The two fault-like lines go away, and the pass itself says once that it was
interrupted.

## Goal
A person who stops a drive reads that it was interrupted, once, and no line
that looks like a fault. Ticket goal: a signal reads as interrupted in
`driven_slugs` and `standing`.

## Non-goals
Other reads' wording on a signal (`programme wait`, the plan read). The git
gate's cut (budget) keeps its own line. No change to exit codes.

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour
- A signal during the stranded entries' git reads prints no
  "stranded work not taken" line.
- A signal during `driven_slugs`' listing prints no git "interrupted" line.
- In both cases the pass ends right after `read_stranded` as skipped with
  reason `interrupted`, the wording every other cut pass already uses. It
  makes no event and prunes no stranded key. The process exits 130 or 143
  as before.
- A real read failure with no signal pending is said as before.

## Phases
- [x] Phase 1 — quiet the two reads and end the pass as interrupted:
  `crates/greenlift/src/cli/programme/drive/intake.rs`,
  `crates/greenlift/src/cli/programme/drive/read.rs`,
  `crates/greenlift/src/cli/programme/drive/steps.rs`,
  `crates/greenlift/tests/programme_drive.rs`,
  `changes/signal-reads-as-interrupted.md`.
  - `intake.rs`: `read_standing` says a `Failed` read only when
    `(self.interrupted)()` is false; `standing` reads the branch tips through
    `reap::RealProbes`, not `reap::Real`, so a signal ends that git at once;
    `driven_slugs` skips the eprintln when
    `error.is_interrupted()`, as it already does for out of time.
    `add_finish_events` checks `(self.interrupted)()` before each finish
    decision and immediately after evaluating `finishes`, returning before
    any further event creation or `say_given_up` call when interrupted.
    Add a regression with a foreign-map branch whose driven-map listing is
    interrupted, followed by an own-map closed-ticket branch with an
    exhausted, not-yet-reported failed finish event. Assert no failure line,
    no `session_given_up` notification, and no persisted `failed_said` change.
  - `read.rs`: `read_stranded` treats a pending signal like a cut: heads stay
    listed, no event is made. A signal can also arrive later, during
    `driven_slugs` inside `add_finish_events`, so the `stranded: N ticket(s) ->
    events` line is said after that call, and only when no signal is pending.
  - `steps.rs`: `prepare`, after `read_stranded`, returns
    `Err(io_error(CutBySignal))` when a signal is pending, after
    `reads::check(self.gate, self.slug, &self.dir_arg)?` so a budget cut still
    fails the pass with its own line. `prepare.rs`
    already turns that into `skipped = "interrupted"`.

## Decision log
- 2026-12-27 — stop the pass after `read_stranded` rather than print a new
  line in each read, because silencing alone would leave a pass that says
  "nothing to start" after a signal, and the skip reason already says it once.
  decided-by: agent (ADR-0080)

## Verification
- Phase 1: two integration tests in `programme_drive.rs` hang a git under a
  `drive follow-ups` and send SIGTERM. Both seed
  `orchestrator/stranded.json` with an entry for the repository holding a
  `NeedSession` branch of another map (without it `standing` runs no git and
  `driven_slugs` never runs). (a) hangs the `for-each-ref` of the branch tips
  (`standing`); (b) has the fake git leave a marker on that listing and hang
  every later git, so the concurrent gits of `programmes_of` (`driven_slugs`)
  are the ones held. Each asserts exit 143 within 10 s of the signal,
  `skipped: interrupted` on stderr as the only stderr line naming
  an interruption, and no "stranded work not taken". Each also asserts that
  stdout says `idle: interrupted`, with no `nothing to start` and no
  `stranded:` line. Both fail on the
  unchanged code.
- Phase 1: a unit test in `drive/intake/tests.rs` runs `read_stranded` with a
  parked head that would make an event and `interrupted` true, and asserts no
  pending event and the head's key still listed. It fails without the
  `read.rs` change.
- `make check` as the commit gate.

## Implementation review
- implementation-review: approve-with-changes; plan closed, verification reworded, pending-events assert added. 116k, 88 s.
- backend: approve-with-changes; #1 fixed; deliberate: #2, the frontier read already cuts, early stop only saves work. 78k, 60 s.
- lang:rust, unix, tui: approve. 65k/77k/58k, 79/71/54 s.
- Delta on the test commit: implementation-review approve-with-changes (gate result recorded below); backend approve. 35k/30k, 32/34 s.
- deliberate: no unit case for the reordered `stranded:` count, it would count interrupt polls.

## Outcome
Implemented, 2026-12-27. Observed, superseding the wording under
Verification where they differ:
- Four signal tests (branch tips and driven-maps listing, SIGINT and
  SIGTERM): pass. On the unchanged source all four fail, still running 10 s
  after the signal. stderr names the interruption twice, `skipped:
  interrupted` and the existing `greenlift: interrupted; nothing more was
  started`.
- `drive/intake/tests.rs`: the signal unit test and the finish-loop
  regression pass; both fail on the unchanged source.
- `cargo test -p greenlift --bin greenlift cli::programme::drive`, clippy
  and fmt: pass.
- `make check` was not run by hand. The commit gate ran 32 checks, all
  passing; it skips `cargo test` in this repository's mode, which the push
  gate runs.
- Relais: the worker run `run-6639707080ec5-f230` was cancelled for a small
  scope overflow (the changelog fragment). Its verify successor
  `run-663973466ae23-61b9` failed on one test this diff does not touch,
  `closing_the_terminal_ends_the_viewer_within_a_second`, which passed when
  run alone afterwards. The ticket is held for that run state.
- The integration test's `events.json` assertion (line "pending-events
  assert added" below) could not fail and was removed; the unit test covers
  the kept key and the missing event.
- Relaunched session, after a rebase onto main: `cargo test -p greenlift
  --bin greenlift cli::programme::drive` and `--test programme_drive` pass.

## Full reviews (reference)
Round 1, all approve-with-changes: backend (2 findings, 77k, 80 s), lang:rust
(3, 77k, 89 s), unix (3, 72k, 103 s), tui (2, 38k, 43 s); all applied.
Round 2, backend: resolved; 2 low. Codex: 2 findings; #1 applied; backend
re-run resolved it, 1 low.

Carried into implementation:
- add `drive/intake/tests.rs` to the Phase 1 file list;
- take the `stranded:` count before `add_finish_events`;
- (codex, medium) also cover SIGINT, the `pass.log` line and unchanged events;
- the finish-loop regression raises the signal after the first check;
- that regression is also a Verification row.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=1724c9ea0c2c -->
