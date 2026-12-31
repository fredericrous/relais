---
status: done
branch: prog/fleet-orchestrator/dusty-stag-a-restarted-cutover-job-can-revert-while-a-kille
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/dusty-stag-a-restarted-cutover-job-can-revert-while-a-kille
plan-id: p-01MB6EXZ9WCRHWM7JBVEF5QY44
---
# A restarted cutover job waits for the killed job's install

## Review panel
📍 relais · 3 phases · 0 releases · next: Phase 1. Panel: architect, backend, lang, po, tui, unix, codex.
👉 **Decide:** none — approve if waiting on an inherited lock is the right signal.
**Changed by review:** lock instead of process group; install output to files; a real launchd check.
**Verdicts:** approve-with-changes after 2 rounds and Codex; low findings carried into implementation.
📄 Full reviews: [2026-12-31-restart-waits-for-orphaned-install.reviews.md](2026-12-31-restart-waits-for-orphaned-install.reviews.md)

## Picture
```
job --> sh gate (own session, holds install.lock)
  |       record install_session in receipt, send "go"
  |       sh execs `greenlift install` --> claude (own group)
  X SIGKILL: install and claude run on, lock held
restart --> revert: wait while lock held
              (after 900 s: SIGKILL the lock holders)
            --> freeze_for_revert --> revert
```
The restarted job reverts only once the killed job's install has ended.

## Goal
Ticket dusty-stag: after a real SIGKILL during step 7, a restart inside the install's remaining
seconds must end `reverted`, not `revert_failed` (heavy-barn: the orphan recreates
`~/.local/state/greenlift` after the revert moved the state back).

## Behaviour
- `swap` starts `greenlift install` with its own `Popen` behind a `/bin/sh` gate, in a new
  session. The script is `read -r go || exit 1; exec "$@" </dev/null`. The job writes
  `install_session` (the gate's pid, which `exec` keeps) to the receipt, then sends the line. A job
  that dies first leaves EOF: nothing installs.
- The install's stdout and stderr go to `install.out` and `install.err` (0600) in the job's
  directory, never to pipes: an orphan writing to a reader-less pipe gets EPIPE and may panic.
  `swap` reads its error tail from `install.err`.
- The gate and what it execs inherit an exclusive `flock` on `install.lock` there. The job takes
  it with `LOCK_NB` (failing, naming the file, when held) and closes its own descriptor once the
  gate has started.
- On a step timeout `swap` SIGKILLs every process of the session.
- `revert`, before `freeze_for_revert`, whenever `settings_write` started (an install that
  returned can leave a `claude` step behind): while the lock is held, wait, honouring signals
  at each poll. After `STEP_TIMEOUT_SECS`, SIGKILL every holder of the lock (`lsof -t`), and, only
  when a holder is in the recorded session, every process of that session (`os.getsid`); the
  lock still held 30 s later fails the revert, and the receipt's `next` gives
  `kill -9 $(/usr/sbin/lsof -t <lock>)` before anything else.
- Why the lock, not a group: `greenlift` runs each `claude` step in a process group of its own, so
  the gate's group can be empty while `claude` still writes. A free lock means nothing is waited for
  or killed. A held lock does not vouch for the recorded number, which an unrelated session may
  have reused: it is signalled only when a lock holder is in it.
- Waiting rather than killing at once: the install ends in seconds, and the revert is written for
  a finished install.
- The wait writes three notes at most, never one per poll: on entry, before a SIGKILL, and when
  the install has ended.

## Phases
### Phase 1: the job
`scripts/greenlift-cutover.py`: `Mac.install`, `Mac.install_running`, `Mac.end_session`,
`Job.await_install`, the call in `revert`, the `next` of a `revert_failed`.

### Phase 2: tests
`scripts/test_greenlift_cutover.py`, against real processes: see the Verification rows.

### Phase 3: the scratch case
`scripts/greenlift_cutover_scratch.py`: case `overlap`: the `claude` wrapper runs the real plugin
install, then sleeps long enough to outlast an unfixed revert (measured on the unfixed run);
SIGKILL the job, restart at once (the `launchctl kickstart` stand-in). Then the ticket's
Resolution, `status = "closed"`.

## Verification
| Check | Expected | Actual |
|---|---|---|
| `overlap` against the unfixed job | `revert_failed` | `revert_failed`: the greenlift state "exists again" |
| `overlap` with the fix | lock held at restart, the log shows the wait before `tick loop frozen` | lock held; wait logged before the freeze (PASS) |
| `overlap` with the fix, end state | `reverted`; `~/.local/state/greenlift` holds only what was seeded | `reverted`, only the seeded files (PASS) |
| `overlap` once on a real launchd job over a scratch home, `launchctl kickstart` | the same | `reverted`; lock held at kickstart, free after |
| record save fails after the gate starts | the install never runs | unit test passes |
| `swap` step timeout, a grandchild in its own group | `Failed`, no process of the session left | unit test passes |
| lock holder outside the recorded session | the revert waits, then kills the holder only | unit test passes |
| lock free | the revert proceeds and signals nothing | unit test passes: holder killed alone |
| install returned, a descendant still holds the lock | the revert waits for it | unit test passes |
| `KilledInTheInstall` | `job.run()` returns 1 and the home reads as relais | unit test passes |
| `signals`, `term`, `swap` scratch cases | pass | PASS, all three, on 785d61d62 |
| `relais programme check` | exit 0 | exit 0 |

Run on 2026-12-31 on this Mac with relais 0.125.0+fabric.1 and the greenlift 0.129.0 release.
`scripts/test_greenlift_cutover.py`: 34 tests pass. The `overlap` sleep became a hold that ends
when the state moves back, or after 45 s: a fixed 90 s sleep outlasted the whole unfixed revert.

## Implementation review
- implementation: approve-with-changes twice; findings fixed, rows recorded here; 182k, 150 s.
- backend and unix: approve-with-changes, then approve; all fixed.
- lang:rust was the wrong seat for Python; its monotonic-clock finding fixed; redeclared lang:python.
- lang:python: approve-with-changes; 4 low deliberate, left as ticket leftovers (chaining, stdout, loop).

## Non-goals
- The `claude` settings write after a restore (ticket wavy-stream).
- A kill during the revert's own old-binary install.
- `KeepAlive` or any change to the launchd plist.

## Code review
- relais: backend, lang:python, unix (tui left out: the person-facing changes are a few log notes and one command in the receipt's `next`; architect left out: no contract or module added)

<!-- panel: repos=relais adds= reviewers=architect,backend,lang:rust,po,tui,unix body-sha=1d3ea30f23fd -->
