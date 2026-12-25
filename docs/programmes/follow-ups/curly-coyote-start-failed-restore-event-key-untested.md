+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# No test pins start_failed's restore of the event key

## Question

Filed from [f113](f113-start-failed-disk-low-suffix-untested.md)'s Resolution. `start_failed` in `crates/relais/src/cli/programme/drive/runs.rs` first puts the event key back: it reinserts the `previous` entry, or removes the key when there was none, and writes the events file, before it warns. The unit tests of `spawn_failure_cause` in `drive.rs` (`a_full_disk_spawn_failure_warns_with_the_disk_low_suffix` and `an_ordinary_spawn_failure_warns_without_the_suffix`) cover only that helper. f113 left the restore unasserted. Should a test pin it, so that a failed spawn with a previous entry leaves that entry in the store and a failed spawn with none leaves no entry for the key?

## Look at

- `start_failed` in `crates/relais/src/cli/programme/drive/runs.rs`: the `match previous` block and the `events.write` call before the warning.
- The two `spawn_failure_cause` unit tests in `crates/relais/src/cli/programme/drive.rs`, and `crates/relais/tests/programme_drive.rs`, to see whether an integration test already asserts the restore under another name.

## Answer looks like

A test that drives `start_failed` with `Some(entry)` and with `None` and asserts the events store after each call: the entry is restored, or the key is absent. If an existing integration test already asserts this, a Resolution that names it.
