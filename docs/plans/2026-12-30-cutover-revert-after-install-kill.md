---
status: done
branch: prog/fleet-orchestrator/hazy-glider-test-a-cutover-revert-after-a-kill-during-the-pl
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/hazy-glider-test-a-cutover-revert-after-a-kill-during-the-pl
plan-id: p-01MB4HJQRQRXHN5MM2KBTY26ZN
---
# Cutover revert after a kill in the install

## Review panel

👉 **Decide:** none — approve if fakes for the binaries are enough, with real reading left to the scratch run.
**Changed by review:** foreign stop seeded `own_stop: true`; paths shell-quoted; stricter fakes (Codex).
📍 relais · 1 phase · 669 words · next: land the plan, then the test. Panel: backend, lang:python, tui, unix (sonnet-5-6), codex (high).
**Verdicts:** 4 approve; 2 Codex mediums carried and done; words 589 → 669 (×1.14).

## Picture

```
switch ... swap: binaries placed, settings_write = "started"
                 `greenlift install --claude --hooks` writes settings.json
                 -- killed here (no settings_after) --
login: Job(receipt).run()
   phase swap -> end_failed -> revert
     settings.json back (the half-written one kept as .replaced)
     old binary back, `migrate --revert`, old plugin back
     `relais --version` (0.125.0, reads ~/.local/state/relais)
     lift: `relais orchestrator start` only when the stop is the job's
```

The kill leaves only the receipt; the restart reads it and reverts, and the
test checks each line of that revert on a temporary home.

## Goal

The cutover job's suite (`scripts/test_greenlift_cutover.py`) proves that a job
killed during step 7's plugin install reverts on its next start to the layout
relais 0.125.0 reads (real state directory, old binary, old plugin; fakes stand
in for the binaries, so real reading is left to the scratch run), and that the
revert lifts the orchestrator's stop only when that stop is the job's own.

## Non-goals

- Any change to `scripts/greenlift-cutover.py`. A defect the test finds is
  fixed in this branch only if it is a one-line fix; otherwise the test is
  marked and a ticket is listed as a leftover.
- The macOS scratch run (`greenlift_cutover_scratch.py`); launchd itself.

## Code review

- relais: backend, lang:python, unix (tui left out: a test only, no output a person reads changes)

## Stock option

none, because the change is one test in an existing unittest suite, with no
dependency.

## Phases

- [x] Phase 1 — the test and the ticket's closure:
  `scripts/test_greenlift_cutover.py`,
  `docs/programmes/fleet-orchestrator/hazy-glider-test-a-cutover-revert-after-a-kill-during-the-pl.md`

## Behaviour

A new test class `KilledInTheInstall` in the suite, run by CI's existing
`python3 scripts/test_greenlift_cutover.py` step (ubuntu), so no CI change:

1. A temporary home holds a migrated fleet as `migrate` leaves it: a real
   `~/.local/state/greenlift` with `ledger.sqlite` and `orchestrator/stop.json`,
   `~/.local/state/relais` a symlink to it, the journal present, and
   `~/.claude/settings.json` naming no greenlift.
2. Fake executables, POSIX `sh` with absolute paths baked in, each quoted for
   the shell (`shlex.quote`), append each call to a log:
   - the old `relais` (`staged/relais.old`, and `bin/relais` before the swap):
     `--version` prints `relais 0.125.0` only when `~/.local/state/relais` is a
     real directory holding the ledger, else exits 1; `orchestrator start`
     removes the stop file under that directory; `install --claude --user
     --write` enables `relais@relais-local`.
   - the new `greenlift` (`staged/greenlift`): `migrate --revert --dry-run`
     exits 0; `migrate --revert` moves the state back and removes the journal;
     `install --claude --hooks --user --write` writes a settings.json that
     names `bin/greenlift`, disables the relais plugin and enables greenlift's.
   - `claude` on `PATH`: `plugin list --json` from a directory of enabled
     plugins, `plugin uninstall`, `plugin marketplace remove`.
3. `Job.swap()` runs for real with `mac.attempt` wrapped so that the install
   command runs and then a `BaseException` is raised, which is what a SIGKILL
   leaves: nothing after the install runs. The receipt on disk is the only
   carrier into the restart.
4. A fresh `Mac` and `Job` from that receipt run `run()`, with the tick loop's
   process calls stubbed (`signal_loop`, `watch_over`, `processes`) as the
   other `Ends` tests do.
5. Two cases, the job's own stop and a stop whose reason is someone else's.
   Both receipts say `own_stop: true` (in the second, someone replaced the
   job's stop), so only `is_our_stop` keeps the foreign one.
   The stderr of `run()` is captured and passed as the message of the exit-code
   assert. Both assert: outcome `reverted`; `~/.local/state/relais` a real directory and
   `~/.local/state/greenlift` and the journal gone; `bin/relais --version`
   prints `relais 0.125.0`; `bin/greenlift` gone; settings.json equal to the
   copy from before and the half-written one kept as `settings.json.replaced`;
   `relais@relais-local` enabled and greenlift's not. The own case asserts one
   `relais orchestrator start` and no stop file; the other asserts no
   `orchestrator start` call and the foreign stop file unchanged.

## Verification

- `python3 scripts/test_greenlift_cutover.py`: observed `Ran 24 tests`, `OK`
  (both new tests included); also `OK` with `TMPDIR='/tmp/hazy a*b'`, and the
  new class `OK` with its fakes run by `/bin/dash`.
- Mutations of `scripts/greenlift-cutover.py`, one at a time, each reverted
  after its run; observed:
  - without the killed-inside-the-install branch of `revert`: the foreign case
    fails the settings.json equality (the old install's settings kept), the own
    case fails `3 != 1` (`revert_failed`: the fake `orchestrator start` refuses);
  - without the `is_our_stop` term in `lift`: the foreign case fails
    (`['relais orchestrator start'] is not false`);
  - a lift right after `migrate --revert`: the own case fails `3 != 1`;
  - settings restored before the old plugin's install: the foreign case fails
    the settings.json equality, the own case `3 != 1`.

## Implementation review

- implementation-review (opus): approve-with-changes, then approve on the Delta; fixed the unbounded `--version` call and the Verification results (95k + 43k, 39 s + 36 s).
- backend (sonnet): approve, no finding (75k, 59 s).
- lang:python (sonnet): approve, no finding (67k, 24 s).
- unix (sonnet): approve, no finding (62k, 20 s). An earlier hand-briefed pass's fixes (half-written settings at the kill, docstring, patcher name) came first.

## Full reviews (reference)

Round 1 (body e4818c9595c6):

- backend (sonnet, 40k, 36 s): approve-with-changes. 1 [high] the foreign-stop
  case short-circuits on `own_stop`, so dropping `is_our_stop` cannot fail it:
  accepted. 2 [low] the Goal claims more than fakes show: accepted.
- lang:python (sonnet, 38k, 32 s): approve-with-changes. 1 [high] same as
  backend#1: accepted (duplicate). 2 [low] same as backend#2: accepted (duplicate).
- unix (sonnet, 49k, 23 s): approve-with-changes. 1 [high] same as backend#1:
  accepted (duplicate). 2 [low] quote the baked-in paths: accepted.
- tui (sonnet, 30k, 36 s): approve-with-changes. 1 [high] same as backend#1:
  accepted (duplicate). 2 [low] keep `run()`'s stderr as the assert message:
  accepted.

Round 2 (body 7fb4953fedf1): backend (29k, 15 s), lang:python (26k, 29 s),
tui (16k, 9 s), unix (21k, 7 s): approve, every round-1 finding resolved, no
new finding.

Codex (high effort): approve-with-changes, both carried into implementation
and done there. 1 [medium] the fake old install writes no settings, so a
restore moved before it would pass: the fake now writes settings.json, and a
restore moved before the install fails both cases. 2 [medium] an early lift
would pass the final assertions: the fake `orchestrator start` now exits 1
unless state, settings and plugins are all back, and a lift moved right after
`migrate --revert` fails the own-stop case.

<!-- panel: repos=relais adds= reviewers=backend,lang:python,tui,unix body-sha=7fb4953fedf1 -->
