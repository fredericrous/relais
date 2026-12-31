---
status: done
branch: prog/fleet-orchestrator/brisk-lens-second-signal-during-the-programme-load-s-git-re
repos: [greenlift]
adrs: []
ticket: relais:fleet-orchestrator/brisk-lens-second-signal-during-the-programme-load-s-git-re
plan-id: p-01MB6QFTB5Q7DC3ZS7CDZM845W
---
# Second signal leaves no load git

## Review panel

📍 greenlift · 1 phase · 539 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Verdicts:** 1 approve-with-changes; 6 carried; words 355 → 539 (×1.52).
👉 **Decide:** none, approved with the programme.
**Changed by review:** guard covers the stderr wait; exit bound corrected; repeat-quits lines reworded.
📄 Full reviews: [sidecar](2026-12-31-second-signal-leaves-no-load-git.reviews.md)

## Picture

```
2nd Ctrl-C, load git supervised?
  today: no guard ──▶ greenlift dies, git runs on
  after: guard    ──▶ recorded ──▶ git killed ──▶ exit 130
```

The picture shows a second signal during a load `git`, today and after.

## Goal
A person or supervisor who signals a drive twice while the programme load runs
`git` no longer gets back a dead greenlift with that `git` still running.

## Non-goals
- The first signal's handling (SIGKILL of the load's reads is ticket keen-silo).
- Commands that do not defer signals (`list`, `check`).
- `git` calls outside the programme load.
- The `ssh` a killed fetch may leave; a terminal Ctrl-C reaches it directly.

## Code review
- greenlift: backend, lang:rust, unix (tui: the `stranded` first-signal line)

## Behaviour
- While a `git` of the programme load is supervised, a second signal of the same
  kind is only recorded; greenlift stops after that `git` is dead.
- The load's fetch is then killed at once, without its 2 s grace (`git` alone, as
  the first signal's SIGTERM is). A fetch killed this way cannot remove its lock
  files; the drive names those it left.
- Every other load `git` is already killed by the first signal; the second one
  no longer overtakes that kill.
- The fetch's guard spans the whole fetch. The stderr wait after its `git` is
  reaped can be unbounded, so it also ends on a second signal
  (`interrupt::second_asked()`), however early that signal came; the fetch then
  reads as interrupted. A third pseudo-terminal test holds stderr open after a
  failed fetch and ends the drive with two Ctrl-C.
- After the kill of another load `git`, pipes a survivor holds can delay the exit
  by `PIPE_DRAIN_GRACE` (5 s) each for stdout, stderr and stdin in turn: up to
  10 s (15 s with input), during which further Ctrl-C does nothing.
- `stranded`'s first-signal line no longer promises that a repeat always quits:
  `greenlift: stranded: stopping after this step; repeat quits once git ends`.

## Phases
- [x] Phase 1: hold `interrupt::reading()` around each load `git`, cut the fetch
  grace on `interrupt::second_asked()`, reword the `stranded` and `reap` lines, state the rule
  in the feature file, with pseudo-terminal tests (the fetch one also asserts
  an exit under 1.5 s after the second Ctrl-C, below the 2 s grace):
  `crates/greenlift-programme/src/programme/load/git.rs`,
  `crates/greenlift-programme/src/programme/load/fetch.rs`,
  `crates/greenlift-core/src/procs.rs`,
  `crates/greenlift/src/cli/programme/stranded.rs`,
  `crates/greenlift/src/cli/programme/reap.rs`,
  `changes/ctrl-c-hand-run-reap.md`, `changes/second-signal-load-git.md`,
  `crates/greenlift/tests/programme_drive.rs`,
  `features/stop-a-running-command.md`,
  `crates/greenlift/tests/it/feature_map.rs`,
  `features/work-programme-tickets.md`

## Verification
| Check | Expected | Actual |
|---|---|---|
| `cargo test -p greenlift --test programme_drive a_second_ctrl_c` | 3 pass | 3 pass; 0 of 20 repeat runs failed |
| each test 20 times with its guard removed | fetch and stderr: 20 fail; read: most fail | fetch 20, stderr 20, read 19 of 20 failed |
| the fetch test with the `second_asked()` cut removed | fails on the 1.5 s bound | failed (exit 101) |
| the stderr test with the wait's `second_asked()` arm removed | fails on the 1.5 s bound | failed at 2.02 s |
| 20 runs under 24 busy processes on 12 cores | pass | 0 failed; second Ctrl-C to exit at most 148 ms (fetch test) |
| `cargo test -p greenlift --test programme_drive` | pass | passed |
| `cargo test -p greenlift --test it feature_map` | pass | passed |
| `make lint-windows` | pass | passed |

## Implementation review
- implementation-review (opus): approve-with-changes; findings fixed, plan results recorded here; ~45–115k tokens a round.
- backend, lang:rust: approve; unix, tui: approve at an earlier tree.
- deliberate: a survivor holding a killed git's pipes still ignores Ctrl-C up to 15 s (follow-up).
- deliberate: the 2 s limit test uses the real grace, not an injected one.

## Decision log
- 2026-12-31: from the code review: a first signal now leaves a failed fetch's
  stderr wait 2 s (`FETCH_GRACE`), and both repeat lines say `repeat quits once
  git ends`.
- 2026-12-31: carried from round 2, done in Phase 1: `reap`'s line and its change
  note drop the same promise as `stranded`'s (`reap.rs`,
  `changes/ctrl-c-hand-run-reap.md`); a fragment `changes/second-signal-load-git.md`.
- 2026-12-31: the guard sits in `run_git_refusable` and `fetch_process`, the two
  places every load `git` passes through, not at each call site.

<!-- panel: repos=greenlift adds= reviewers=backend,lang:rust,tui,unix body-sha=18299cc3e66a -->
