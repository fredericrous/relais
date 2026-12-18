+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: no change; f140 already pins the disk_low suffix with two tests.

`start_failed` builds its warning from `spawn_failure_cause`, the helper that
holds the suffix. f140 (commit 6e880ef3a) added
`a_full_disk_spawn_failure_warns_with_the_disk_low_suffix` and
`an_ordinary_spawn_failure_warns_without_the_suffix` beside it in
`crates/relais/src/cli/programme/drive.rs`. A change to the disk-full branch
fails the first. The restore of the event key is not asserted by a new test
here: the ticket asked only for the suffix, which is pinned.
