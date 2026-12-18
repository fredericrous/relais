+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# No test pins the disk_low suffix of a failed start

## Question

Filed from f104's final answer (`follow-ups`, 2026-12-13, PR #931). `start_failed` in `crates/relais/src/cli/programme/drive.rs` now holds the failed-spawn restore and warning that f104 moved out of `start_run`. Its warning carries the "(disk_low: the attempt is kept)" suffix, and no test asserts it: the text moved unchanged, and the session accepted that as a deliberate gap in the plan. Should a test pin the suffix, so that a change to the disk-full branch of `start_failed` fails a test?

## Look at

- `start_failed` in `crates/relais/src/cli/programme/drive.rs`, and the disk-full path that adds the suffix.
- `docs/plans/2026-12-12-drive-functions-under-100-lines.md`: the "Not added" deviation and the delta low kept as `deliberate`.
- `tests/programme_drive.rs`: the tests whose names mention a full disk (see f105's Resolution for the four).

## Answer looks like

A test in `tests/programme_drive.rs` (or a unit test beside `start_failed`) that drives a failed spawn with a full-disk cause and asserts the suffix in the warning and that the attempt is kept; or a Resolution that says the existing four tests already assert it.
