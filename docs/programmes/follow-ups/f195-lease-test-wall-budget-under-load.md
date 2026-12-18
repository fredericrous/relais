+++
type = "task"
mode = "afk"
status = "closed"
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

gist: the lease test raced its own whole-run wall clock (3 s; 1.6 s idle), not the lease wait; budget is now 60 s.

The budget is read only when the run waits on its own lease, so it can be
generous at no cost on the passing path. Under a storm of 4 full runner suites
(660 s each) the 3 s budget failed 3 of 4 runs. With 60 s, 20 runs beside 3
full suites all passed, slowest 7.57 s; 60 s is ~8x that. Controlled time was
not used: the wait is bounded by the engine's real run clock, which is what
the test proves the run does not wait on. No retry, no `#[ignore]`.
