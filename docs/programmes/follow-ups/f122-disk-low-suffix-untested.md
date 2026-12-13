+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The disk-full suffix of `start_failed` has no test

## Question

Filed from f104's session's final answer (PR #931). `start_failed` in `cli/programme/drive.rs` adds the ` (disk_low: the attempt is kept)` suffix to the warning when a failed spawn's error reads as a full disk. That text moved unchanged in the extraction, and no test asserts it: a search for `attempt is kept` finds only the source line. Should a test pin the warning for a full-disk spawn failure, and check that an ordinary spawn failure warns without the suffix?

## Look at

- `start_failed` and `drive::run_disk_full` in `crates/relais/src/cli/programme/drive.rs`.
- The disk-full tests in `crates/relais/tests/programme_drive.rs`, which f105 names.

## Answer looks like

A test in which a failed spawn whose error is a full disk warns with `(disk_low: the attempt is kept)`, and one in which an ordinary failure warns without it. Both pass with the behaviour unchanged.
