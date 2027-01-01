---
status: done
branch: prog/fleet-orchestrator/ample-magnet-a-second-signal-during-reap-reclaim-or-clone-git
repos: [greenlift]
adrs: []
ticket: relais:fleet-orchestrator/ample-magnet-a-second-signal-during-reap-reclaim-or-clone-git
plan-id: p-01MB7GWVB48BGYJ6VAK9RND8Q0
---
# Second signal guards reclaim and clone git

## Review panel

📍 greenlift · 1 phase · 827 words · next: done. Panel: backend, lang:rust, tui, unix (sonnet); codex (high).
**Verdicts:** 3 approve-with-changes, 1 approve; 2 carried; words 624 → 827 (×1.33); codex: 1 medium carried.
👉 **Decide:** none, approved with the programme.
**Changed by review:** reap dropped (no flag-cancelled git); one test per guard site; wider RealProbes scope stated.
📄 Full reviews: [sidecar](2027-01-01-second-signal-guards-reap-reclaim-clone.reviews.md)

## Picture

```
2nd Ctrl-C, reclaim / clone git cancelled by the flag?
  today: no guard ──▶ greenlift dies, git runs on (own group)
  after: guard    ──▶ recorded ──▶ git killed ──▶ exit 130
```

The picture shows a second signal during a flag-cancelled `git` of
`reclaim` or `repos clone`, today and after.

## Goal
A person or supervisor who signals `programme reclaim` or
`programme repos clone` twice while one of its flag-cancelled `git` calls runs
no longer gets back a dead greenlift with that `git` still running. This is
ticket ample-magnet of the fleet-orchestrator map, from brisk-lens's leftovers.

## Non-goals
- The first signal's handling: each of these `git` calls is already killed at
  once by it (`OnCancel::Kill`); that does not change.
- `programme reap`'s own `git` runs other than its `git fetch` (already a
  guarded read): all go through `Real`, cancel `None`, its probes included.
  Its map loads are already guarded. Its launches probe (a `greenlift` child,
  flag-cancelled, no guard) is left for a follow-up.
- `reap`'s uncancelled removals (`Real`: `git worktree remove` and the cleaners,
  cancel `None`). A removal is meant to finish, never be left half done; a
  guard there would make a second Ctrl-C wait up to an hour. They stay
  unguarded, as the Rules already say for a child that does not watch the
  signal.
- Flag-cancelled runs that do not pass through the three guarded functions
  (the drive's other probes, `file-inbox`): listed as a leftover, not changed
  here.
- Reads through `run_read_with_timeout`: already guarded.
- The line `reunite` prints when a signal cancels `git remote get-url` (it
  suggests `git remote add origin`): listed as a leftover, not changed here.

## Code review
- greenlift: backend, lang:rust, unix (tui left out: no line printed changes)

## Behaviour
- A new `procs::run_interruptible(command, wall, stdin)` is `run_with_timeout`
  with the deferred interrupt flag as its cancel, under an
  `interrupt::reading()` guard for the whole run, the pipe drain included. It
  is the one entry for a `git` the signal ends at once.
- `reap.rs`'s `run_process` takes that path when its runner cancels on the flag
  (`RealProbes`), so every run of that runner is guarded: `reclaim`'s `git`
  probes, `stranded`'s board read and probes, and the drive intake's
  `branch_tips`. The feature file's Rules say so.
  `Real` keeps `run_with_timeout` with no cancel and no guard.
- `repos/clone`'s `quiet_git` (the clone, the config and bundle put-back,
  `ls-remote`, and `reclaim`'s fetch and `ls-remote` through it) and
  `reclaim`'s `git_fed` (`rev-list`, `cat-file`, `bundle create`) go through
  `run_interruptible`.
- So a second signal of the same kind during any of these `git` calls is only
  recorded; the wait kills the `git`'s group (already asked by the first
  signal) and the command stops with 130 or 143, as after one signal.
- The feature file's second-signal rules and both second-signal scenarios name
  these calls, and `feature_map.rs` gains rows for the new guard sites. The
  Rules also say that a child that left the group and holds a pipe can delay
  the exit by about 10 s, 15 s with stdin (the pipe drain), during which repeated signals of that
  kind are ignored.

## Phases
- [x] Phase 1: add `run_interruptible` in
  `crates/greenlift-core/src/procs.rs`; use it in
  `crates/greenlift-programme/src/programme/reap.rs` (`run_process`),
  `crates/greenlift-programme/src/programme/repos/clone.rs` (`quiet_git`) and
  `crates/greenlift-programme/src/programme/reclaim/repository/git.rs`
  (`git_fed`); three pseudo-terminal tests in
  `crates/greenlift/tests/programme_repos.rs`, one per guard site (`reclaim --yes`
  stuck in `status --porcelain` for `run_process`, `reclaim --yes` stuck in
  `rev-list --stdin` for `git_fed`, `repos clone` stuck in `clone` for
  `quiet_git`), each with a stuck fake `git` that ignores
  SIGINT and SIGHUP, matched on one call that runs under the flag (the pty harness of
  `programme_drive.rs` moves to a module both test files include); wait 200 ms
  after the fake `git` is up, so the wait is at its 20 ms pace, then type
  Ctrl-C, wait 2 ms (under the wait's 20 ms pace, the window brisk-lens's
  read test uses), type Ctrl-C again, then assert greenlift exits and that
  `git` is dead within 5 s; state the rule in
  `features/stop-a-running-command.md`, rows in
  `crates/greenlift/tests/it/feature_map.rs`; a fragment
  `changes/second-signal-reclaim-clone.md`.

## Verification
| Check | Expected | Actual |
|---|---|---|
| the three new tests, each 20 times, with the guard removed (today's code) | each fails at least 15 of 20 (git left running) | 11, 14, 15 of 20 (probe, fed, clone): two below 15; the 2 ms second Ctrl-C lands inside the wait's 20 ms pace only most of the time |
| the three new tests, each 20 times, with the guard | 20 pass | 20 of 20 each; 10 of 10 each again after the review fixes |
| `cargo test -p greenlift --test programme_repos` | pass | passed (worker; relais verify run-663f9f827d80c-e3f0 accepted) |
| `cargo test -p greenlift --test programme_drive a_second_ctrl_c` | pass | passed (3 tests), after the review fixes |
| `cargo test -p greenlift --test it feature_map` | pass | passed (3 tests) after the review fixes and again on the rebased tree; the 3 new tests also passed there |
| `cargo test -p greenlift-core -p greenlift-programme` | pass | passed in the relais verify run (one unrelated `outage` test flaked once for the worker, passed on rerun) |
| `make lint-windows` | pass | passed (worker run) |

## Implementation review
- implementation-review (opus): approve-with-changes, then Delta approve-with-changes; doc, Rule list and reap wording fixed, plan recorded here; ~128k + 50k tokens, 62 s + 37 s.
- backend: approve-with-changes, Delta approve; exit assertion tightened; deliberate: the 2 ms window stays (as brisk-lens's read test), a deterministic drain-window test is a follow-up.
- lang:rust: approve-with-changes, Delta approve; `reading()` doc and SIGINT assertion fixed. unix: approve.

## Decision log
- 2027-01-01: the guard sits in one `procs` helper, used by the three places
  these calls pass through, not at each `git` call site; `Real`'s uncancelled
  removal stays unguarded (decided-by: agent (ADR-0080)).
- 2027-01-01: from the panel: `programme reap` has no flag-cancelled `git`
  (its CLI runs on `Real`, and its fetch is a guarded read), so the ticket's
  reap case is answered by that reading, not a test (decided-by: agent
  (ADR-0080)).
- 2027-01-01: implementation by relais run-663f8f81c984a-167c8 (budget_exhausted: its
  verification ran out of wall time), verified by run-663f9f827d80c-e3f0 (accepted).
  Its early reclaim test drafts ran the host's real `brew cleanup -s`; the landed
  tests stub every cleaner and `find` and use a scratch `TMPDIR`.

<!-- panel: repos=greenlift adds= reviewers=backend,lang:rust,tui,unix body-sha=8bbad0331fc0 -->
