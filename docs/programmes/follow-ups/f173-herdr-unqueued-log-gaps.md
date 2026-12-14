+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The herdr "could not queue" line has untested paths and drops two cases

## Question

Filed from [f141](f141-herdr-pending-write-failure-unlogged.md)'s final answer (PR #1021), whose reviewers rated these gaps low. `herdr::note_unqueued` logs `herdr: could not queue; <ticket> gets no pane (<error>)`. Left over: (1) when `current_exe()` fails on a skipped launch, nothing is queued and nothing is logged; (2) the failed-herdr-call path and the drain loop's re-queue path share the helper but have no test of their own, only the skipped-launch path does; (3) the logged error carries no file path; (4) timestamp formatting now exists in three places. Which of these is worth a change, and which stays as a Resolution?

## Look at

- `crates/relais/src/programme/herdr.rs` (`queue_pending`, `note_unqueued`) and `crates/relais/src/cli/programme/launch.rs` (`open_pane_for`).
- f141's Resolution.

## Answer looks like

A merged change that logs the `current_exe()` failure, tests the other two call paths, names the queue file in the error, and shares one timestamp formatter; or a Resolution that says per point why it stays.

## Resolution

gist: all four points changed: a `current_exe()` failure is logged, the two other call paths are tested, the error names the queue file, and one `utc_stamp` replaces the herdr and watch copies.

- `queue_launch` logs `could not queue; <ticket> gets no pane (current executable: <error>)` when the executable cannot be named (test `an_unnamed_executable_is_logged_with_its_ticket`).
- A failed herdr call and a drain-loop re-queue each have a test with a fake herdr that blocks the queue file (`a_failed_herdr_call_whose_queue_write_fails_is_logged_with_its_ticket`, `a_queued_pane_that_cannot_be_requeued_is_logged_with_its_ticket`).
- `queue_pending`'s error reads `<watch>/herdr-pending: <error>`.
- `watch::resume::utc_stamp` replaces six copies in `herdr.rs`, `watch/resume.rs` and `watch/roots.rs`. The two copies in `runner/review/candidates.rs` and its test stay: another module, another log.
- Plan: `docs/plans/2026-12-14-herdr-unqueued-log-gaps.md`.
