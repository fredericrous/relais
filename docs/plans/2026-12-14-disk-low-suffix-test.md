---
ticket: relais:follow-ups/f140-disk-low-suffix-untested
---
# Pin the disk_low suffix of a failed spawn warning

## Why

`start_failed` in `crates/relais/src/cli/programme/drive.rs` adds
` (disk_low: the attempt is kept)` when a failed spawn's error reads as a
full disk. No test asserts it.

## Change

Lift the suffix choice out of `start_failed` into a private pure function
`spawn_failure_cause(error: &std::io::Error) -> &'static str`, which
`start_failed` calls. Behaviour is unchanged. Two unit tests in the file's
`tests` module: an `ENOSPC` error ("No space left on device") yields the
suffix; a `NotFound` error yields the empty string.

## Verification

`cargo test -p relais spawn_failure_cause`, then `cargo clippy` and fmt.

## Code review

backend
