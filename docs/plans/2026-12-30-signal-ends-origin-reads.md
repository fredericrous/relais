---
status: done
branch: prog/fleet-orchestrator/primal-kelp-the-ship-step-and-a-live-pass-read-origin-throug
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/primal-kelp-the-ship-step-and-a-live-pass-read-origin-throug
plan-id: p-01MB30R86H00R7AKJ3CDS8NBHC
---
# A signal ends a live pass's origin reads

## Review panel
👉 **Decide:** none — approve if a read a signal cut defers its step and is never a failure.
📍 relais · 1 phase · 1089 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex (gpt-6-astra).
**Changed by review:** SIGTERM before SIGKILL; `gh run list` covered; the drive stops after a cut reap.
**Verdicts:** tui, unix approve; backend, lang:rust, codex approve-with-changes; 4 carried; words 823 → 1089 (×1.32).
📄 Full reviews: [2026-12-30-signal-ends-origin-reads.reviews.md](2026-12-30-signal-ends-origin-reads.reviews.md)

## Picture

```
 live pass                     Ctrl-C while a read of origin hangs
 ---------                     -----------------------------------
 ship:     get-url, pr view    today:  waits out 20 to 60 s, then says
 reap:     fetch origin                "fetch failed" or "push failed"
 push:     ls-remote origin
 stranded: fetch, ls-remote,   after:  Runner::read --signal--> git killed
           get-url                       `--> Interrupted --> step deferred
```

A hung read of origin used to hold a live pass to its wall and then count as
a failure; after this plan the signal ends the read and the step waits for
the next pass.

## Goal
A person who presses Ctrl-C (or a supervisor that sends SIGTERM) while a live
pass waits on a hung read of origin sees the pass exit within seconds, with
no `git`, `gh` or `curl` left behind and nothing recorded as failed. This
finishes what PR #1657 did for the checkouts' listing.

## Non-goals
- Commands that change something keep running to their end on a signal:
  `greengate land`, `greengate ship`, `gh pr create`, `gh run rerun`,
  `git rebase`, `git worktree add` and `remove`, `merge_turn.py`.
- Local git reads (`rev-parse`, `worktree list`, `lsof`) stay as they are.
- Standalone `programme reap` does not defer signals; a Ctrl-C there can still
  leave its `git` running.
- `programme reclaim` and the clones already cancel (`quiet_git`).
- A `git fetch` its wall kills can still leave a ref lock; these steps do not
  name it (the up-front fetch does).

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour
- `Runner` gains `read`, for a command that changes nothing but
  remote-tracking refs. It answers `Err(ReadFailure::Interrupted)` when a
  deferred signal ended it, `Err(ReadFailure::Failed(why))` otherwise. The
  default calls `run`; `Real` and `RealProbes` pass the interrupt flag, and
  the probe's `LockFree` wrapper forwards `read`. A cut read's group gets
  SIGTERM, then SIGKILL 1 s later, so git removes its own lock files; every
  other run keeps the SIGKILL alone.
- **Ship step.** `Forge::open` and the pull request read go through `read`.
  Once a signal is pending after them, nothing is settled, whatever they
  answered: no `HELD` event even past the 2 h limit, and `greengate ship` is
  not started. The ask stays recorded, so the next pass asks again. The pass
  says `ship of <ticket> deferred to the next pass: interrupted`.
- **Reap and lossless reap** (`fetch origin`, `fetch --prune origin`): a cut
  fetch leaves each worktree `deferred to the next pass`, not
  `UNKNOWN: fetch failed`, and adds no failure. The drive then ends its pass
  as interrupted right after the closed-ticket reap, and again after the
  lossless one, so no measuring, give-back or later step starts.
- **Push of an ended session** (`ls-remote origin` after `greengate land`
  exited 0): a cut proof writes no failure marker and no `push_failed` or
  `pushed` event; the pass says
  `push of <ticket> not confirmed: interrupted; the next pass checks it`, on
  the report only (not `warn`, which counts a failure). The next pass finds the
  tracking ref at the head and has nothing to push, or lands again, which
  changes nothing on origin.
- **Stranded pass** (`fetch origin <base>`, `ls-remote origin` for a head and
  for the merge line, `Forge::open`, the rerun step's `gh run list`): a cut
  read ends the step as `deferred`, with no `step_failed` in the ledger, no failure line, no unread merge line,
  and the pull request in flight kept. A cut read of the merge line starts no
  rebase. A proof cut after `greengate land` writes no failure marker. The
  check that a branch is still free passes `Interrupted` through; it does not
  turn it into `its head cannot be read`.
- Exit codes stay 130 and 143, with each command's own last line.

## Phases
- [x] Phase 1 — reads of origin end on a signal and defer their step:
  `crates/greenlift-core/src/procs.rs` (SIGTERM first on a cut read),
  `crates/greenlift-programme/src/programme/reap.rs` (`read`, `ReadFailure`,
  the reap fetch), `crates/greenlift-programme/src/programme/reap/lossless.rs`,
  `crates/greenlift-programme/src/programme/reap/push.rs`
  (`Pushed::Unconfirmed`),
  `crates/greenlift-programme/src/programme/stranded/act.rs`
  (`Halt::Interrupted`),
  `crates/greenlift-programme/src/programme/stranded/turn.rs`
  (`Turn::Interrupted`),
  `crates/greenlift-programme/src/programme/stranded/forge.rs`
  (`ForgeError::Interrupted`),
  `crates/greenlift-programme/src/programme/stranded/probe.rs` (`LockFree`),
  `crates/greenlift-programme/src/programme/stranded/pass.rs`,
  `crates/greenlift/src/cli/programme/drive/ship.rs`,
  `crates/greenlift/src/cli/programme/drive/steps.rs`,
  `crates/greenlift/src/cli/programme/stranded/repository.rs`; tests in
  `crates/greenlift/tests/programme_drive.rs`,
  `crates/greenlift/tests/programme_stranded.rs`,
  `crates/greenlift-programme/src/programme/stranded/pass/tests.rs`;
  `changes/signal-ends-origin-reads.md`, and the ticket's Resolution.

## Decision log
- 2026-12-30 — a typed `read` on `Runner` rather than handing the steps
  `RealProbes`: the same steps also push and merge, which a signal must not
  cut, and a caller must tell a cut read from a failed one.
  decided-by: agent (ADR-0080)
- 2026-12-30 — "a live pass" covers the drive's own steps and the stranded
  pass it starts: both read origin on `reap::Real`.
  decided-by: agent (ADR-0080)
- 2026-12-30 — a cut stranded step still removes its throwaway worktree: it is
  a short local removal, and a worktree left behind holds the ticket's branch
  checked out, so a relaunched session could not take it before the next
  sweep. decided-by: agent (ADR-0080)

## Verification
Phase 1, each signal sent to the process's pid alone while a fake `git` or
`gh` hangs; each asserts exit 130 (or 143) within 5 s, no hung pid alive 2 s
later, and no failure recorded. Each process test must fail on the unchanged
source; each unit test must fail with its call site put back to `run`.
- Ship, SIGINT, `remote get-url origin` hung, the ask first made over 2 h
  ago: no outcome in `events.json`, no `HELD` event, no `greengate ship`,
  and the `ship of <ticket> deferred` line.
- Ship, SIGTERM (143), `gh pr view` hung: the same.
- Ship, SIGINT, Forgejo origin, the pull request `curl` hung: the same.
- Reap, SIGINT, `fetch origin` hung: worktree kept, `deferred to the next
  pass`, no `fetch failed`, and no measure of an ended session's worktree.
- Lossless reap, SIGINT, `fetch --prune origin` hung: the same.
- Push, SIGINT, `ls-remote origin` hung after a land that exits 0: no marker
  under `push-failed`, no `push_failed` event, the `not confirmed` line.
- Stranded, SIGINT, `fetch origin main` hung in a merge step: no
  `greengate ship`, no failure line, no failed attempt in `stranded.json`.
- Stranded, SIGINT, `ls-remote origin` hung before a step: the same.
- Stranded, SIGINT, `gh run list` hung in a rerun step: no `gh run rerun`, no
  failed attempt in `stranded.json`.
- Unit, with a runner whose `read` answers `Interrupted`: the merge line's
  `ls-remote` starts no rebase and notes no unread line; `Forge::open`
  defers the pull request step; a proof cut after a land writes no marker.
- Unit, `procs.rs`: a cut read whose child removes a lock on SIGTERM leaves
  no lock; one that ignores SIGTERM is killed within 2 s.
- `make check` as the commit gate.

## Implementation review
- Earlier rounds: approve-with-changes; `read_code` takes `Option<Interrupt>`, the rerun test's log, a group-wide signal and the release note fixed.
- Final tree: implementation-review (opus, 177k, 89 s) approve; deliberate: no Features section, the merge line's `config --get` also goes through `read`.
- backend (140k, 119 s), unix (90k, 43 s), tui (88k, 61 s): approve, no finding.
- lang:rust (106k, 81 s): approve-with-changes; deliberate, left to follow-up: `merged` wraps a cut read in `MergeAfter`, `RunError` printed with `Debug`.

## Outcome
Implemented, 2026-12-30, by relais run `run-663d5bdce21b5-10474`. It ended
`budget_exhausted` while the full suite still ran, with no check red; its
candidate was applied and verified by hand. Observed:
- The nine signal tests pass: six in `programme_drive.rs` (ship `get-url`,
  `gh pr view`, `curl`; reap; lossless reap; push proof), three in
  `programme_stranded.rs` (base fetch, head listing, `gh run list`). Each exits
  130 or 143 within 5 s, with no hung pid left. So do the three stub-runner
  tests in `stranded/pass/tests.rs` and the two in `procs.rs`.
- Mutations: `Real::read` calling `run` turns all nine red. Removing the stop
  after the reap turns only the reap case red; after the lossless reap, only
  the lossless one. No SIGTERM turns the lock case red, no SIGKILL the
  ignored-SIGTERM one.
- Each stub-runner test turns red, alone, with its own call site back on `run`.
- The existing signal, ship and push tests (24 run) still pass.
- After the review fixes: clippy on the three crates, all targets, exits 0;
  `programme_drive` 109 passed, `programme_stranded` 18 passed, and the
  `read_code` unit test passed.
- The ignored-SIGTERM test allows 10 s, not the 2 s of Verification: a loaded
  host needs the room, and the child sleeps 30 s.
- After the rebase onto `05121aadc0` (one conflict, two test blocks appended at
  the end of `programme_drive.rs`, both kept), `make check` exits 0 with
  greenspotter 0.24.0, the pinned version. The signal tests (20 in
  `programme_drive`, 3 in `programme_stranded`, filter `a_sig`) passed five runs
  in a row at load 11 to 13. After the second rebase (clean), the tests of
  `greenlift-core`, `greenlift-programme`, `programme_drive` (114) and
  `programme_stranded` (18) pass. After the third rebase (conflicts in the two
  appended test blocks and one feature-map rule, both sides kept),
  `programme_drive` (117) and `programme_stranded` (18) pass.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=7111c4274df9 -->
