+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# The twenty parallel claims test is flaky under load

## Question

`twenty_parallel_claims_exit_zero_and_write_one_value` fails under load: the claim lock stays held for 2 s, so a claimant outwaits its pass. Filed from alpine-bakery's session (2026-12-25). Is the 2 s hold the test's own fake, or a real hold the claim passes keep too long (f01 made them wait out a brief lock of 30 ms)?

## Look at

- `crates/relais/tests/programme_merge_install.rs:211`, the test.
- The claim lock and its wait in `crates/greenlift-programme/src/programme/claim/`.
- f01 and f14, which touched the same lock wait.

## Answer looks like

- The cause, shown by a run that fails every time under a forced load, or a written account of what was tried.
- A fix that removes the race; a longer timeout or a retry alone is not enough.
- 50 runs in a row pass under load. Faster test runs are the person's priority: the test must not get slower.
