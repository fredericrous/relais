+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Test the launch wait-error path

## Question

`relais programme launch`: the wait-error path in `cli/programme/launch.rs` `run()` (the "lost sight of session" branch) has no test. A `Running` fake whose `try_end` errors would cover it, now that `run` takes `&dyn Launcher` (found as a t05 review follow-up, 2026-12-01).

## Look at

- `crates/relais/src/cli/programme/launch.rs` (the "lost sight of session" branch of `run()`)
- The `Launcher` trait's `try_end` in `crates/greenlift-programme/src/programme/launch.rs` and its fakes

## Answer looks like

A test in which a fake launcher's `try_end` returns an error and `run` prints the "lost sight" lines and returns `CliError::Operational`.

## Done when

- The test exists and fails when the branch is removed.
- The repository's tests pass.
