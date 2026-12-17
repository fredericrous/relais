---
status: open
branch: prog/follow-ups/f195-lease-test-wall-budget-under-load
repos: [relais]
ticket: relais:follow-ups/f195-lease-test-wall-budget-under-load
---
# The lease test's wall budget stops racing a loaded runner

## Goal

`a_lease_this_run_could_not_give_back_is_not_waited_on` sets
`max_wall_seconds = 3` and the run it drives (worktree, worker, verification)
takes 1.56 s unloaded, so a loaded windows runner pushed it past 3 s and it
ended `BudgetExhausted` (v0.102.0, #712). The test races the run's whole wall
clock, not the lease wait. `tests.holds-under-load` (ADR-0113): the budget must
only matter on the failing path.

## Steps

1. Set the test's `max_wall_seconds` from the slowest of 5 loaded runs ×2,
   floored at a value far above load jitter; the happy path never reads it, a
   regression (waiting on the own lease) still ends interrupted at the budget.
   No retry, no `#[ignore]`. Controlled time is not used: the wait under test
   is bounded by the engine's real run clock, which the test must reach to
   prove the run did not wait on it.
2. Record the measured durations in the commit.

## Code review

- relais: none — a test constant
