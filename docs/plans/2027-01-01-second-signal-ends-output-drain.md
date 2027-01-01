---
status: done
branch: prog/fleet-orchestrator/pastel-bow-a-killed-load-git-s-surviving-output-holder-keep
repos: [greenlift]
adrs: []
ticket: relais:fleet-orchestrator/pastel-bow-a-killed-load-git-s-surviving-output-holder-keep
plan-id: p-01MB7PCF3VVYAC4V52Z0TC4NZ0
---
# Second signal ends the output drain

## Review panel
📍 greenlift · 1 phase · 675 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt-6-astra).
**Verdicts:** 3 approve, 1 approve-with-changes; 3 carried (1 codex); words 490 → 675 (×1.38).
👉 **Decide:** none, approved with the programme.
**Changed by review:** receive before asking the signal; the holder proven alive; unit cases named.
📄 Full reviews: [sidecar](2027-01-01-second-signal-ends-output-drain.reviews.md)

## Picture

```
1st Ctrl-C ─▶ git killed ─▶ survivor holds its pipes
  today: drain 5 s + 5 s (+ 5 s stdin), 2nd Ctrl-C ignored ─▶ exit
  after: drain ── 2nd Ctrl-C ─▶ drain ends ─▶ exit 130
```

The picture shows a killed load `git` whose output a survivor still holds.

## Goal
A person or supervisor who signals a command twice no longer waits up to 10 s
(15 s when `git` was given input) because a process that outlived a killed `git`
still holds its output.

## Non-goals
- A `git` that ended by itself and left such a process: its output may be the
  answer, so its drain keeps the full grace.
- The wait after a single signal, and the 5 s grace itself.
- A line telling the person that a second Ctrl-C ends the drain: after one signal
  the wait stays silent, as today.
- Killing the survivor, which left the process group greenlift may kill.

## Code review
- greenlift: backend, lang:rust, unix (tui left out: no output change)

## Behaviour
- After greenlift killed a child (a cancel or the wall), the waits for its
  stdout, stderr and stdin end within 50 ms of a second signal of the same kind. Each
  wait receives for one step before it looks at the signal, even when that signal
  already came, so a pipe that has ended stays `Complete`. A cut output is `Captured::Partial`,
  saying a second signal ended the wait: `<pipe> was still open when a second signal
  ended the wait after the process group was killed; a surviving descendant may hold it`.
- The end stays `Cancelled` or `TimedOut`, which no caller reads as an answer, so
  cutting its output loses nothing.
- A child that ended by itself is drained as today, whatever signals came.
- With no second signal, every wait and message is as today.
- It holds for every child of `procs.rs`'s shared runner, the programme load's
  `git` calls and the guarded reads included.

## Phases
- [x] Phase 1: one helper waits for a pipe's thread up to `PIPE_DRAIN_GRACE` in
  short steps and stops on `interrupt::second_asked()` when greenlift killed the
  child; `collect` and `prompt_delivered` use it. A fourth `a_second_ctrl_c_*`
  pseudo-terminal test: a fake `git` whose child left the group (`perl`
  `setpgrp`) holds stdout and stderr, stuck on `for-each-ref` (a runner read, not
  the fetch); the holder writes its pid after `setpgrp`, `git` writes `hung` only
  once that file exists, and the test asserts the holder is still alive after the
  drive exits, then kills it; the second
  Ctrl-C comes once that `git` is dead. Unit tests of `collect` and
  `prompt_delivered` with an injected stop, and the feature file's rule:
  `crates/greenlift-core/src/procs.rs`,
  `crates/greenlift/tests/programme_drive.rs`,
  `features/stop-a-running-command.md`,
  `crates/greenlift/tests/it/feature_map.rs`,
  `changes/second-signal-output-drain.md`

## Verification
| Check | Expected | Actual |
|---|---|---|
| the new pseudo-terminal test without the fix | fails: the drive waits about 10 s | failed: no exit 10 s after the second Ctrl-C; no holder left |
| `cargo test -p greenlift --test programme_drive a_second_ctrl_c` | 4 pass; exit 130 under 1.5 s after the second Ctrl-C | 4 pass; 142 ms |
| the new test 20 times | 20 pass | 20 pass; at most 150 ms |
| unit: result already sent, stop true | `Complete`, all bytes | as expected |
| unit: pipe never ends, child killed, stop true | returns under 1 s, `Partial` naming the second signal, bytes read so far kept | as expected |
| unit: pipe never ends, child ended by itself, stop true | waits the full 5 s grace, today's message | as expected |
| unit: stdin never read, child killed, stop true | `prompt_delivered` returns `Ok` under 1 s | as expected |
| `cargo test -p greenlift-core procs` | the four above and the existing tests pass | 42 pass |
| `cargo test -p greenlift --test it feature_map` | pass | 3 pass |
| `make lint-windows` | pass | passed |
| `cargo test -p greenlift-core -p greenlift` on the tree rebased on 0f97d79d25 | pass | pass, exit 0 |

## Implementation review
- implementation-review (opus): approve-with-changes; round 1 discards and `Partial` doc fixed. 108k + 101k, 46 s + 32 s.
- backend, lang:rust (sonnet): approve after the finished-pipe test was made to wait for its reader. unix: approve twice.
- closed: the whole `greenlift-core` and `greenlift` suites passed on the rebased tree (rnd mode: the workspace suite runs on main).
- deliberate: no `## Features` section, since Phase 1 names the feature file.
- deliberate: a doubled SIGTERM (exit 143) has no terminal test; both signals share `second_asked()`.

## Decision log
- 2027-01-01: the drain ends on the second signal, not on the kill: after one
  signal the killed child's last output may still be named in an error.
- 2027-01-01: implemented by relais run `run-663fa37607671-6a05`, which ended
  `budget_exhausted` in the full test gate; its candidate was applied unchanged.

<!-- panel: repos=greenlift adds= reviewers=backend,lang:rust,tui,unix body-sha=02b92c2f3ddd -->
