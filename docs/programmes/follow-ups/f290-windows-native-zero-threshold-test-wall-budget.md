+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A native runner test ends on the wall budget on windows-latest

## Question

Why did `runner::tests::native::a_contract_threshold_of_zero_turns_the_guard_off_with_no_stop_and_no_shadow_line` end `BudgetExhausted` (wall budget) instead of `Interrupted` (`native.rs:984`) on `windows-latest`? Seen in run 50597504814 on PR #1252; the same test passed in run 50590117238. The wall budget is too tight for a slow runner.

## Look at

- `crates/relais/src/runner/tests/native.rs`, near line 984: the test's wall budget and what it waits for.
- [f195](f195-lease-test-wall-budget-under-load.md)-style fixes: a test's budget sized to the work it waits for, not to a fast machine.

## Answer looks like

The test's wall budget no longer decides its outcome on a slow runner (a larger budget, or a wait on the event it expects), shown green across repeated `windows-latest` runs, merged.
