---
ticket: relais:follow-ups/f140-disk-low-suffix-untested
plan-id: p-01M9SQQRYSG0NAD7RZSC113G83
---
# Pin the disk_low suffix of a failed spawn warning

## Review panel

👉 **Decide:** none — approve if a pure helper and two unit tests pin the suffix.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-5).
**Changed by review:** the constructor of the disk-full error named; the exact literal asserted; verification states its result.
**Verdicts:** round 1: 4 approve-with-changes; round 2: 2 approve-with-changes (low/medium, carried: errno cfg gate, test names, mutation check); words 168 → 215 (×1.28); remove 0, merge 0.

## Picture

```
start_failed -> spawn_failure_cause(err)
  -> "" or " (disk_low: the attempt is kept)"
```

The warning picks its suffix in one pure function that two tests pin.

## Why

`start_failed` in `crates/relais/src/cli/programme/drive.rs` adds
` (disk_low: the attempt is kept)` when a failed spawn's error reads as a
full disk. No test asserts it.

## Change

Lift the suffix choice out of `start_failed` into a private pure function
`spawn_failure_cause(error: &std::io::Error) -> &'static str`, which
`start_failed` calls. Behaviour is unchanged: the helper body is the existing `run_disk_full(Some(error.to_string().as_bytes()), None)` if/else moved over, and `start_failed` keeps its `{error}{cause}` format. Two unit tests in the file's
`tests` module: an `io::Error::other("No space left on device (os error 28)")` (fixed text, platform-independent; Display: "No space left on device (os error 28)", built so the test goes through the real Display text, not `ErrorKind::StorageFull`) yields exactly the
suffix ` (disk_low: the attempt is kept)`; a `NotFound` error yields the empty string.

## Phases

- [x] Phase 1 — extract the helper and test it: `crates/relais/src/cli/programme/drive.rs`

## Non-goals

No change to the warning text or to `run_disk_full`.

## Verification

`cargo test -p relais spawn_failure_cause`, then `cargo clippy -p relais --all-targets -- -D warnings` and `cargo fmt --check`.

## Code review

- relais: none — one private pure helper and two unit tests; implementation-review approved (backend and rust profile reviews also ran, approve)

## Full reviews (reference)

All findings were low or medium. Carried into implementation: the disk-full test builds its error with fixed text (platform-independent, so no cfg gate).

<!-- panel: repos=relais -->
