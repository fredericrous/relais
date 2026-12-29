---
status: done
branch: prog/fleet-orchestrator/mellow-fox-the-integration-test-s-55-s-bound-keeps-the-test
repos: [relais]
ticket: relais:fleet-orchestrator/mellow-fox-the-integration-test-s-55-s-bound-keeps-the-test
plan-id: p-01MB1X4DTGA5X5CCFRJ0SZ9318
---
# The origin-wall integration test drops its clock

## Review panel

📍 relais · 1 phase · 352 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 2 approve, 2 approve-with-changes; 3 carried; words 308 → 352 (×1.14).
👉 **Decide:** none — approve if the call log and unit tests replace the clock (decided-by: agent (ADR-0080)).
**Changed by review:** second unit test cited; load script fails loudly.

## Picture

```
drive --dry-run: h1 h2 h3 hang, one 30 s wall => 33 s
  keep a bound: 2 x 33 = 66 s > 60 s (two unshared walls): catches nothing
  drop it:      call log + the one stderr line stay
  wall in sum:  unit test a_checkout_unseen_once_the_wall_is_spent_...
```

No margin makes the bound both load-safe and useful, so it goes.

## Goal

`hung_checkouts_cost_one_origin_wall_in_a_round_and_are_named` passes under
load: it makes no wall-clock assertion (rule `code.test-load`, ADR-0113).

## Decision

Drop the check rather than widen it (decided-by: agent (ADR-0080)). The round
takes 33 s idle, so twice the slowest loaded run is at least 66 s, above the
60 s the bound was there to reject. The call log already proves each hung
checkout is asked once. That the wall is shared in sum is proved by the unit
test `a_checkout_unseen_once_the_wall_is_spent_is_not_started`
(`crates/greenlift-programme/src/programme/load.rs`): once one resolution has
spent the wall, a later one's read is not started. That a read gets only what
is left of the wall is held by
`hung_origin_reads_share_one_wall_across_resolutions` in the same file.

## Phases

- **Phase 1** (`crates/greenlift/tests/programme_drive.rs`): in that test,
  delete `let started = Instant::now();`, `let elapsed = started.elapsed();`
  and the `assert!(elapsed < Duration::from_secs(55), …)` line; say in its doc
  comment that it asserts no duration, and which two unit tests hold the sum.
  `Instant` and `Duration` stay imported for other tests. Every other
  assertion stays.

## Verification

- The test five times in a row with a `yes >/dev/null` load on every core
  (bash, an EXIT trap kills the loads). Capture each run's output, without a
  pipe into `grep -q`; `exit 1` at the first run whose cargo status is non-zero
  or whose output lacks `1 passed`. The script exits 0.
- `cargo fmt --check`; `cargo clippy -p greenlift --all-targets`; the commit
  and push gates.

## Non-goals

No production code change. No change to the unit tests or to the other
wall-clock bounds in this file or in `procs.rs`. No change fragment: tests only.

## Code review

- relais: none — a deleted assertion in one test; implementation-review covers it

## Verification results

- Correction to Decision and Phase 1, as built: the doc comment names one unit test, the one that holds the sum. `hung_origin_reads_share_one_wall_across_resolutions` does not prove that a read gets only what is left of the wall.
- The test five times under a `yes` load on every core: exit 0, 35-36 s each, load up to 36, no `yes` left.
- `cargo fmt --check` and `cargo clippy -p greenlift --all-targets -- -D warnings`: clean.

## Full reviews (reference)

Round 1: backend approve (32k, 30 s); lang:rust approve-with-changes (1 low: cite the second unit test, applied; 31k, 32 s); tui approve (18k, 13 s); unix approve-with-changes (1 medium: load script exits 1 on failure, applied; 21k, 17 s).
Round 2: backend approve-with-changes (1 medium, carried: `hung_origin_reads_…` holds only that the shared wall ends a hung read, not the sum or the remainder; 28k, 46 s); lang:rust approve-with-changes (1 low, carried: `a_timeout_cut_short_by_the_shared_wall_is_listed_as_not_read` holds the remainder; 43k, 40 s); tui approve (1 low, carried: the load script prints the failed run; 22k, 26 s); unix approve (10k, 6 s).
The test's doc comment therefore credits the sum to `a_checkout_unseen_once_the_wall_is_spent_is_not_started` alone.
codex: not run (a three-line test deletion).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=0ae094763aab -->
