+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The lease test runs out its wall budget on a loaded runner

## Question

`runner::tests::a_lease_this_run_could_not_give_back_is_not_waited_on` ended `BudgetExhausted` (wall budget) on windows-latest CI for the v0.102.0 release PR #712 (run 47201319708), and passed on main's #711 merge with the same code (inbox, 2026-12-03). Under `tests.holds-under-load` (ADR-0113), which time does the test race, and how does it stop racing it?

## Look at

- The test in `crates/relais/src/runner/tests/` and the wall budget it sets.
- Whether the behaviour (a lease not given back is not waited on) can be shown with controlled time (`tests.no-real-waits`) rather than a real wall budget.
- Its duration in 5 full `cargo test` runs under host-slot load, against its budget.

## Answer looks like

The test proves the same behaviour with controlled time, or with a budget set from the slowest of 5 loaded runs ×2 and recorded in the commit; it passes 20 runs in a row under `greengate slot run` at ~4 parallel suites. No retry and no `#[ignore]`.

## Resolution
