+++
type = "task"
mode = "afk"
status = "open"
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
