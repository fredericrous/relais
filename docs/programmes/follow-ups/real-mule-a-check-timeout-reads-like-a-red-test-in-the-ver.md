+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A check timeout reads like a red test in the verify failure text

## Question

A verify failure caused by a check TIMEOUT reads "the verified candidate fails: amont@baaf62aa", the same as a red test. Render each failing label with its `ended.describe()` (`attempt.rs:1415-1422`), for example "amont@baaf62aa (timed out)", with a test in `crates/relais/src/runner/tests/` (seen in run-662ef4a45265a-15126: two 1200 s timeouts of pre-commit-cargo-test queued behind host slots).

## Look at

- `crates/relais/src/runner/attempt.rs` (the "the verified candidate fails" message, near line 1435)
- `crates/relais/src/runner/tests/`

## Answer looks like

Failure text that names a timed-out label as such, with a test.

## Done when

- A timeout renders `<label> (timed out)`.
- The repository's tests pass.
