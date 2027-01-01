---
status: done
branch: prog/fleet-orchestrator/still-chalk-a-logout-during-the-cutover-drain-resumes-the-jo
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/still-chalk-a-logout-during-the-cutover-drain-resumes-the-jo
plan-id: p-01MB4PQ1635CYC90GEYRFD1JFX
---
# Cutover logout resumes drain

## Review panel

👉 **Decide:** none — approve if retrying a signal-killed command is right.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:python, tui, unix, codex.
**Changed by review:** wall bounds the retry; `doctor` covered; thaw cannot end the job.
**Verdicts:** 3 approve-with-changes, 1 approve; 7 carried; words 411 → 705.
📄 Full reviews: [reviews](2026-12-31-cutover-logout-resumes-drain.reviews.md)

## Picture

```
logout: SIGTERM to the job and to the command it runs
(phases stop, drain, freeze)

command fails
 |- job has its signal?  yes: exit 1, keep plist and phase,
 |                            resume at the next login
 '- no: command died of a signal?
        yes: thaw, wait one poll, drain again
        no:  failed, as today
```

A command killed by the logout no longer ends the job.

## Goal

A logout during `scripts/greenlift-cutover.py`'s drain leaves the job to resume at the next login, instead of ending it as `failed` with its plist removed.

## Non-goals

- A kill in `clear` or later: those phases still revert, as today.
- launchd's own logout ordering; no real logout is run.
- The drain wall (12 h, wall-clock): a login past it still ends `drain_timeout` if something holds.

## Code review

- relais: backend, lang:python, unix (no tui: no command, prompt or terminal output changes)

## Behaviour

A logout signals the job and the command it is running. The command dies, `Mac.run` or `Mac.dry_run` raises `Failed`, and `Job.attempt` takes `give_up("failed")`. After the change, in the phases that leave nothing to undo (`stop`, `drain`, `freeze`):

- the job already got its signal: any failed command counts as the interruption. The job keeps its plist and phase, lifts nothing, logs ``interrupted: `<command>` failed (<error>); the next login picks the job up``, exits 1; the next login resumes from the drain on the same deadline. The job signal is checked before any thaw, and a thaw whose `ps` fails or is killed (in the retry or in `run`) is logged and never ends the job; the watchdog still thaws on exit.
- the command died of `SIGTERM`, `SIGHUP`, `SIGINT` or `SIGKILL` and the job has no signal (yet): the job logs ```<command>` was killed by <SIGNAME>; draining again in <poll> s``, thaws the loop, waits one poll and goes through `stop`, `drain`, `freeze` again. A job signal that arrives during the wait is then the first case. The drain wall still bounds the repeats (`drain_timeout`): `drain_deadline` is set before the first `stop`, and the retry path itself calls `heed_cancel` and `check_wall`, since a command that dies every time never reaches the checks in `drain`.
- any other failure: `failed`, as today.

A command that traps the signal and exits non-zero before the job gets its own signal still ends `failed`; nothing changed, and the receipt says to arm again.

## Phases

- [x] Phase 1: a `Signalled(Failed)` raised by `Mac.run`, `Mac.dry_run` and `Mac.doctor` (not by `Mac.attempt`), and the retry around `stop` to `migrate` in `Job.switch`: an `except Failed` that re-raises when the phase is not in `UNTOUCHED` (so `clear` and `migrate` still revert), raises `Interrupted` when `stopping`, re-raises unless `Signalled`, and otherwise retries: `scripts/greenlift-cutover.py`; unit tests of the three cases and the wall: `scripts/test_greenlift_cutover.py`; a `logout` case: `scripts/greenlift_cutover_scratch.py`.

## Decision log

- 2026-12-31: retry on the child's signal death rather than wait a grace period for the job's own signal, because the order of the two is not guaranteed and a lone killed command should not park the job until the next login.
- 2026-12-31: the interruption is two `job.log` lines (`interrupted: <error>`, then `run`'s), not the one Behaviour quotes (tui#1 of the panel).
- 2026-12-31: the command-alone scratch run checks the end state and the two `drain: started`; "outcome null, plist kept" meanwhile is checked by the unit tests only.
- 2026-12-31: deliberate: a wall hit on the retry names the killed command in `holders`, not `error`; the retry waits a fixed poll, as the drain does.

- 2027-01-01: beyond Behaviour, from the reviews: the thaw in `give_up` and after a failed revert is guarded too; a job that ends with the thaw still failing says so in the receipt's `summary` and gives the `pkill -CONT` in `next`; the drain's and `migrate`'s poll waits act on a signal within a second.

## Verification

- `python3 scripts/test_greenlift_cutover.py`: the tests of the new behaviour fail on the old script and pass on the new one; the ones for exit 143 and for a kill in `clear` or `migrate` pin what does not change. They use real child processes that kill themselves, through the real `Mac` methods and the real `drain` (no fake raising `Signalled`), and include a `doctor` killed during `freeze` and a `slots` that always dies with a zero wall.
- `python3 -I scripts/greenlift_cutover_scratch.py --release <v0.129.0 assets> logout`: a wrapper on the old binary's `slots` kills the job and itself; the job exits with no outcome, plist kept, phase `drain`; a second run ends `switched`. A second run of the case kills the command alone, once: `outcome` stays null, the plist is kept, the log shows a second `drain: started`, and the same process ends `switched`. Unit tests: repeated signal death in `stop` and in `freeze` with a short wall ends `drain_timeout`; a killed `doctor` in `baseline` retries; a failing `ps` during thaw after the job signal keeps the plist. The same case on the old script ends `failed`. The case also asserts both `job.log` lines (command, signal or error, next step).

## Outcome

Observed on 2026-12-31: unit tests 39 of 39 pass (the run's first 35 against the
old script: 7 fail, 2 error); scratch `logout`, `cancel` and `wall` pass with
v0.129.0 (`logout` against the old script fails).

The relais run `run-663e2dd143632-8dbe` ended `budget_exhausted` (the
`plugin-test` stamp ran 3686 s on a loaded host); its candidate, reviewed, is
this branch. A second session rebased it on 2027-01-01 over the install-lock
change (the conflict was two added test classes, both kept) and added one fix:
the thaw after a failed revert is guarded too, with a test that errors without
it. Observed on the result, review fixes included: 52 of 52 unit tests pass (the old script was run only against the first 35); the scratch `logout`,
`cancel` and `wall` cases pass with v0.129.0. The `pkill` the receipt
prints woke a stopped `relais-tick-loop` process. No real logout was run.

## Implementation review

- 2026-12-31, before the rebase: all four seats passed after one Delta; findings fixed since.
- implementation-review: approve-with-changes, then Delta the same; plan text only, fixed here. 108k 128 s, 52k 38 s.
- backend: approve-with-changes, then approve; stopped-loop receipt and exit-1 test added. 70k 67 s, 27k 31 s.
- lang:python: approve-with-changes, then approve; monotonic pause, chained raise, quoted paths. 65k 51 s, 21k 15 s.
- unix: approve-with-changes, then approve; same stopped-loop finding. 63k 31 s, 19k 14 s.

<!-- panel: repos=relais adds= reviewers=backend,lang:python,tui,unix body-sha=4ecb5ecb574c -->
