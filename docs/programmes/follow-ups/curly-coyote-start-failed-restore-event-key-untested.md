+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# No test pins that a failed first spawn leaves no event entry

## Question

Filed from [f113](f113-start-failed-disk-low-suffix-untested.md)'s Resolution. `start_failed` in `crates/relais/src/cli/programme/drive/runs.rs` releases the reservation, then puts the event key back as it was: it reinserts the `previous` entry, or removes the key when there was none, and writes the events file before it warns. The `Some(entry)` half is pinned: `a_retry_whose_spawn_fails_keeps_its_count` in `crates/relais/tests/programme_drive.rs` breaks a retry's spawn and asserts each ticket entry keeps `attempts == 1` and `state == "started"`. No test asserts the `None` half. Should a test pin that a failed first spawn of an event (no previous entry) leaves no entry for its key in the store, so the next pass sees it as new?

## Look at

- `start_failed` in `crates/relais/src/cli/programme/drive/runs.rs`: the `match previous` block and the `events.write` call before the warning.
- `a_retry_whose_spawn_fails_keeps_its_count` in `crates/relais/tests/programme_drive.rs`, the pattern for a broken spawn (`PATH=/usr/bin:/bin`) and for reading `events.json`.

## Answer looks like

A test that runs one working drive, waits for its results, then breaks the spawn on the next drive (the events' first run). It asserts `failed event` in that drive's output and no entry for those events' keys in `events.json`, and that a later drive with a working spawn starts them. (Breaking the very first drive fails the ticket launch, `failed t1`, and never reaches `start_failed`.) Or a Resolution that names an existing test that already asserts this.
