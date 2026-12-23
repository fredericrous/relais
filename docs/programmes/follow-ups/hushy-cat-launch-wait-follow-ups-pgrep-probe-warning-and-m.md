+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Launch wait follow-ups: pgrep probe, warning, and missing CLI tests

## Question

From the t11 review of `relais programme launches/wait`: move the `pgrep` argv probe into `greenlift_core::procs`; warn once when `pgrep` cannot run; add CLI tests for the 8 h wait bound, `--prune` exiting 1 on a failed delete, an explicit bad `--driver`, and the 24 h no-token cap in `DetachedSession`.

## Look at

- `crates/greenlift-core/src/procs.rs` and the pgrep callers (`crates/greenlift-programme/src/programme/reclaim.rs`, `watch.rs`)
- `crates/relais/src/cli/programme/launches/wait.rs`, `crates/greenlift-programme/src/programme/launch/claude_code.rs` (`DetachedSession`)

## Answer looks like

The probe lives in `procs`, a once-only warning when `pgrep` is missing, and four CLI tests as listed.

## Done when

- Each of the four tests exists.
- The warning is tested.
- The repository's tests pass.
