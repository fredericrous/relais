# Full reviews: every start path asks the host cap

Plan: [2026-12-25-host-cap-on-every-start.md](2026-12-25-host-cap-on-every-start.md)

## Round 1

- **backend** — approve-with-changes (70k, 80 s): 1 high, the release is not once per
  answer; 2 high, the hand launch's lock span and concurrent starts; 3 medium, no
  resolution under the lock; 4 low, the picture omits the hand launch. All
  accepted, 3 in part: the lock covers the claim, as a walk's does.
- **rust** — approve-with-changes (68k, 90 s): 1 high, as backend 1; 2 medium, the guard
  would live through the session; 3 medium, the wait is new code and must be a
  parameter; 4 medium, exclude by key and id, never minus 1; 5 low, three missing
  test rows. All accepted.
- **tui** — approve-with-changes (37k, 30 s): 1 medium, a silent 60 s wait; 2 medium, no
  `next:` on a refusal; 3 medium, other refusals first; 4 low, an unread count
  silently drops its row. All accepted.
- **unix** — approve-with-changes (41k, 55 s): 1 high, the lock across an attached
  session; 2 medium, exit 8 hidden by exit 3; 3 low, the retry drops its flags. All
  accepted.

## Round 2

Every round-1 finding resolved. Carried into implementation:

- backend 1 (medium): a refused hand launch names `relais programme release`, since
  its claim takes a place.
- backend 2 (low): `settle` does not page an entry that released
  (`crates/relais/src/cli/programme/drive/runs.rs`).
- backend 3 (low): the picture's `released` arrow is the event run's only.
- rust 1 (medium): `relaunch` reads the earlier refusals itself and then does not ask.
- rust 2 (medium): a test that `starts.lock` is still held while the claim waits.
- rust 3 (low): a count test with the same ticket id under another key.
- tui 1 (low): the relaunch retry repeats `--dir` and `--session`.
- tui 2 (low): the release line reads
  `released <id>: no host place; starts when one is free`.
- unix 1 (low): an interrupt during the wait exits 130 or 143, never `starts_busy`.
- unix 2 (low): `map.claim_refusal()` is one of the earlier refusals.

Codex: not run, usage limit until 2026-12-26 23:38.
