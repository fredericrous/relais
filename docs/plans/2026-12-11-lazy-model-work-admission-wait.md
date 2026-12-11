---
status: done
branch: prog/host-slot-admission/t40-relais-cumulative-admission-budget
repos: [relais]
adrs: [ADR-0015]
ticket: greengate:host-slot-admission/t40-relais-cumulative-admission-budget
plan-id: p-01M9JE5B49X8KTKZ8SXHDRSYMF
---
# Lazy model-work admission wait

## Review panel

none — approve if one lazy constructor call is the right fix for the incident.
📍 relais · 1 phase · 1 PR · next: Phase 1 (code is written, verify and review). Panel: backend, rust, tui, unix (sonnet).
**Changed by review:** drop-before-tick stated; false output claim removed; baseline query named.
**Verdicts:** 4 approve (rounds 1-2: 3 approve-with-changes first); carried: unbounded wait before first `Queued` (low); words 189 → 369 (×1.95, fixes of wrong or unverifiable statements).

## Goal

A run whose host-slot line kept moving never ends `admission_wait_exhausted`.
Cause (run-661e815b8df8c-1329d, v0.102.0): after host-slot overruns pinned
`admission_waited` one millisecond under `admission_wait_seconds`, the worker
launch (`crates/relais/src/runner/launch.rs`) opened an eager Budget-bound `Wait` around
`gate.admit`; it charged on drop even though the grant was immediate, spent the
last millisecond, and the next host-slot tick ended the run. ADR-0015 already
says a moving host-slot line outlives the budget; this makes the code say it.
Rule chosen: the budget is charged only for time really queued at the
coordinator. A `LazyWait` starts timing at its first tick; launch.rs uses it. A `LazyWait` dropped before any tick charges nothing; after a tick it charges the elapsed time.

## Phases

- [x] Phase 1 — add `LazyWait` and use it for the worker launch: `crates/greenlift-policy/src/policy/budgets.rs`, `crates/greenlift-policy/src/policy/mod.rs`, `crates/relais/src/runner/launch.rs`; becomes one PR.

## Non-goals

No change to the stall window, the overrun accounting, or the coordinator
queue's own exhaustion (existing tests keep it).

## Code review

- relais: lang:rust

## Verification

`a_grant_at_once_after_an_overrun_spends_nothing` (`crates/greenlift-policy/src/policy/budgets.rs`) pins `LazyWait`'s semantics. The launch wiring has no runner-level test: the engine owns its `Budgets`, and pinning an overrun needs a real host-slot line, so the test would build the fixture for the sake of one line. A stub-gate runner test (a gate that skews the clock past `admission_wait_seconds = 1`, then grants at once) was tried and did not discriminate: it passed with the eager wait too, because nothing reads `exhausted()` after the grant until a later host-slot tick. `deliberate:` the wiring is one constructor call, read by implementation-review, and the incident run is the replay (its sequence is what the unit test encodes); the existing overrun and
`queued_admission_counts_against_the_admission_wait_budget` tests stay green.
The `admission_wait_exhausted` message and the `admission_overrun` decision text are
unchanged (no code that writes them is touched).
Post-release observation only: the 7-day count of runs ending `admission_wait_exhausted` with an `admission_overrun` decision (baseline 1 of 2 exhausted runs; the query: runs under `~/.local/state/relais/runs/*/events.jsonl` modified in the last 7 days whose `phase` `blocked` event has reason `admission_wait_exhausted`, counted again with an `admission_overrun` decision) should fall to 0. Time inside `gate.admit` before the first `Queued` is no longer charged as a wait, and this is accepted.

## Outcome

Observed on tree 1150ec9e: `cargo test -p greenlift-policy -p greenlift-verify` ok (includes `a_grant_at_once_after_an_overrun_spends_nothing` and `the_coordinator_queue_keeps_its_exhaustion_after_an_overrun`); `cargo test -p relais queued_admission` ok; `cargo test -p relais runner::tests::budgets` ok. The new test fails with the eager wait (a 5 s drop charge reaches the limit: implementation-review traced it); the stub-gate runner test was built, passed with the eager wait too, and was dropped. A grant at once no longer spends the admission budget; a launch really queued past it still ends `admission_wait_exhausted`.

## Implementation review

- implementation-review: approve-with-changes; verification now recorded above, Phase 1 ticked; no `## Features` section: `deliberate:` no feature Rule changes (drift: aligned with ADR-0015).
- lang:rust: approve-with-changes, 4 low; `deliberate:` full path in `launch.rs` and the tuple borrow stay (style, a code change would restart the review); `Debug` on `LazyWait` dropped, `Budgets` has none.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=371c15234d70 -->
