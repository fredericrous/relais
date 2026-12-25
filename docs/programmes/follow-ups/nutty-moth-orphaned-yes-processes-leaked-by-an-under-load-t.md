+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# Orphaned yes processes leaked by an under-load test

## Question

Four orphaned `yes` processes (pids 38510 38521 38522 38523, parent launchd, about 1.3 cores, alive 4 h 30 on 2026-12-17) look leaked by an under-load test (f195 or f196 lease or red-candidate tests). Find the test that spawns `yes` without reaping it on panic or timeout and make it kill its children.

## Look at

- The f195 and f196 tests: `docs/programmes/follow-ups/f195-lease-test-wall-budget-under-load.md`, `f196-red-candidate-test-fails-under-load.md`
- `grep` for tests that spawn `yes` under `crates/`

## Answer looks like

The test that leaks, and a guard that kills and reaps its children on panic or timeout.

## Done when

- No `yes` process outlives a test run, shown by a run under load.

## Resolution

gist: no test leaks `yes`; a hand-typed zsh trap did, and `scripts/under-load.sh` now gives a CPU load that ends with its command.

**The leak.** No test under `crates/` spawns `yes`, f195's and f196's
included. At 2026-12-17T11:41:14Z the four processes were 4:30:08 old, so they
started at 07:11:06Z. At 07:11:05Z the session of
[f197](f197-owner-record-test-etxtbsy.md) typed, in the Bash tool:

```
trap 'kill $(jobs -p) 2>/dev/null' EXIT; for i in $(seq 4); do yes >/dev/null & done; ...
```

The tool runs zsh. There `$(jobs -p)` is a subshell with no jobs, so the trap
ran `kill` with no argument, and `2>/dev/null` hid the error. Its command had
ended normally, in 36 s. Reproduced: 4 of 4 processes survive. A trap on saved
pids also leaves 4 of 4 when zsh is sent TERM.

**The guard.** `scripts/under-load.sh <burners> <command>` starts burners that
watch the command's pid, then `exec`s it. They end with it, `kill -9`
included, and no trap is involved. `AGENTS.md` names it for a test under load.

**Shown under load.** f197's check under 4 burners: 4 busy during the run, 0
after it, 0 after `kill -9`, and no `yes`. The script's own tests passed 20 of
20 runs beside 12 burners (host load up to 179).

Plan: [docs/plans/2026-12-25-load-dies-with-its-command.md](../../plans/2026-12-25-load-dies-with-its-command.md).
