---
status: done
branch: prog/follow-ups/sunny-hazel-repair-red-main-lint-set-origin-reads-wall-never
repos: [relais]
adrs: []
ticket: relais:follow-ups/sunny-hazel-repair-red-main-lint-set-origin-reads-wall-never
plan-id: p-01MB1A6DHWDG9CZ5PFB21M3C46
---
# Gate the origin wall setter to unix

## Review panel

📍 relais · 1 phase · 237 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (approve).
**Verdicts:** 4 approve; 0 carried; words 221 → 237 (×1.07).👉 **Decide:** none — approve if a narrower cfg is the whole fix.
**Changed by review:** added a `cargo test` check.

## Picture

none: a single cfg attribute changes no mechanism

## Goal
The `lint (fmt, clippy -D warnings)` job passes again on main: its Windows clippy step no longer refuses a test helper that no Windows test calls.

## Non-goals
No change to the origin reads, their wall, or which tests run on which platform.

## Code review
- relais: none — one test-only cfg attribute

## Behaviour
`Gate::set_origin_reads_wall` in `crates/greenlift-programme/src/programme/gitgate.rs` is compiled for `cfg(all(test, unix))` instead of `cfg(test)`. All five callers, in `crates/greenlift-programme/src/programme/load.rs`, are `#[cfg(unix)]` tests (they hang a checkout with unix tools), so on the Windows target the method was dead code (push run 52553037981, reproduced by `make lint-windows`). A future Windows test that needs it fails to compile, which names the fix.

## Phases
- [x] Phase 1 — narrow the cfg: `crates/greenlift-programme/src/programme/gitgate.rs`

## Decision log
- 2026-12-29 — cfg narrowed rather than `allow(dead_code)`, because the attribute then states where the callers are.

## Verification
- Phase 1: `make lint-windows` → exit 0 (before: `method set_origin_reads_wall is never used`). Observed: exit 101 with that error before, exit 0 after.
- Phase 1: `cargo clippy --all-targets -- -D warnings` on the host → exit 0. Observed: exit 0.
- Phase 1: `cargo test -p greenlift-programme --lib programme::load::tests` on the host → exit 0, and the five tests that call `set_origin_reads_wall` are each listed `ok`. Observed: 60 passed, 0 failed; `ok` for `hung_origin_reads_share_one_wall_across_resolutions`, `a_checkout_unseen_once_the_wall_is_spent_is_not_started`, `a_timeout_the_origin_wall_set_is_not_a_cut_of_the_gate`, `a_timeout_cut_short_by_the_shared_wall_is_listed_as_not_read`, `a_hung_checkout_is_asked_once_by_concurrent_resolutions_on_one_permit`. An earlier run failed the first of these (9 of 20 solo runs fail on this loaded host): the open ticket super-window owns that flake.

## Implementation review
- approve-with-changes: plan ticked, results recorded, post-merge CI check moved to the PR body (76k, 30 s).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=75a518254a9d -->
