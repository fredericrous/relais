+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The owner-record test hits "Text file busy" on Linux

## Question

`programme::owner_record::tests::a_release_maps_exits_and_words_its_warnings_on_one_line` flaked with `Spawn("Text file busy (os error 26)")` in the v0.111.0 release run 49063059216 (ubuntu). Its `script()` helper writes a script and executes it without `greenlift_core::test_support::prime_script` (inbox, 2026-12-13). This is the shared-fixed-resource case of `tests.holds-under-load` (ADR-0113).

## Look at

- `script()` in the owner_record tests, and `greenlift_core::test_support::prime_script`, which other tests use for the same write-then-exec race.
- Other test helpers in the workspace that write and exec a script without it (`grep` for the pattern).

## Answer looks like

The helper goes through `prime_script` (or the shared helper replaces it), every other write-then-exec helper found does too, and the test passes 20 runs in a row on Linux under load.

## Resolution

gist: the owner-record test helper (and two more unit-test script writers) prime the script through `prime_script`, with a `prime` guard line, so a Linux ETXTBSY is retried.

`script()` in `owner_record.rs`, the fake `amont` in `greenlift-verify` `run.rs` and the `herdr` stderr test script now write an `if [ "${1:-}" = prime ]; then exit 0; fi` guard and call `greenlift_core::test_support::prime_script`. The 20-run loop under CPU load with `--test-threads=64` passed on macOS (no ETXTBSY there); the Linux evidence is the PR's CI.

Left alone, on purpose: the fakes in `crates/relais/tests/` and `crates/relais/src/cli/programme/launch.rs` log or count their calls, so a prime run would change what they assert on; the `0o755` sites in `heavy/tests.rs`, `install/watcher.rs`, `prune.rs` and `fingerprint.rs` are directories or empty or non-exec files. Plan: [docs/plans/2026-12-17-owner-record-test-etxtbsy.md](../../plans/2026-12-17-owner-record-test-etxtbsy.md).
