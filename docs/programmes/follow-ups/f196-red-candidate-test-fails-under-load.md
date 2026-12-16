+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The red-candidate test fails once in a loaded pre-push suite

## Question

`runner::tests::a_red_candidate_runs_only_its_red_checks_on_the_base` failed once in the t33 pre-push suite (1432 passed, suite 459 s, host load ~7) and passes alone in 2 s; the land log carries no panic text (inbox, 2026-12-09). Under `tests.holds-under-load` (ADR-0113): what does it wait on, and is its setup heavier than the behaviour it checks?

## Look at

- The test in `crates/relais/src/runner/tests/`: its waits, its subprocesses, and any shared fixed resource (a port, a path, a script written and run in place).
- Whether the "only its red checks" decision can be tested as a function below the runner (`tests.cases-below-wiring-above`).
- A repro under `greengate slot run` with the full suite at ~4 parallel, bounded in time (no CPU burners).

## Answer looks like

A named cause with its repro, and a fix that makes the test realistic (controlled time, fewer layers, no shared resource, or a measured limit), passing 20 loaded runs in a row; or a Resolution showing the failure was not the test's, with the evidence.

## Resolution
