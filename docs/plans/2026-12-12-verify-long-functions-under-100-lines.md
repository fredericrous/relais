---
status: done
plan-id: p-01M9NS6WRCRZD3KR5B57QDZAPK
branch: prog/follow-ups/f95-verify-long-functions-under-100-lines
repos: [relais]
ticket: relais:follow-ups/f95-verify-long-functions-under-100-lines
---
# Cut two verify functions below 100 lines

## Review panel

👉 **Decide:** none — approve if cutting both functions into private helpers, behaviour unchanged, is the right fix.
📍 relais · 1 phase · 1 PR · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** error-path and `CheckEnded` invariants stated; characterization tests before the split; baseline 235/2/1 and clippy added.
**Verdicts:** round 1 tui approve, 3 approve-with-changes; round 2 backend, rust approve-with-changes; 6 medium/low carried; words 238 → 413 (×1.7, fixes to verification); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-12-verify-long-functions-under-100-lines.reviews.md)

## Picture
```
 run_attempt (219)  -> clear_junit | spawn_and_wait | ended emit | outcome assembly
 acceptance_gaps (117) -> loop dispatching to one helper per evidence kind
```
Each function keeps its order of effects; the helpers are private to their file.

## Goal

`run_attempt` (`run.rs`, 219 lines) and `acceptance_gaps` (`settle.rs`, 117
lines) are under the 100-line `code.size-signals` limit, their `holds-until`
waivers are gone, and behaviour is unchanged.

## Approach

- `run_attempt`: pull out private helpers in `run.rs`: the junit pre-clear,
  the spawn-and-wait match (returns `Ended`), the `CheckEnded` emit (the
  `ended_with` closure becomes a function), and the outcome assembly. The
  order of events, emits and error paths stays as it is.
- `acceptance_gaps`: one helper per evidence kind that returns the gap
  (`Option<AcceptanceGap>` or a Vec for none/one); the loop only dispatches.
- No change to public signatures, event order or error values.
- Invariants: `own_session` and the host-slot env edits happen before `spawn`;
  `CheckStarted` is emitted before `started` is taken; helpers borrow
  `admitted`, and `drop(admitted)`, the growth record and the timing stay in
  `run_attempt`; `CheckEnded` is emitted exactly once on every exit after
  `CheckStarted` (the `ended_with` function takes events, label and start
  instant). The early `?` returns before `CheckStarted` emit none.
- Before the split, confirm tests green on main for: a spawn error other than
  NotFound, NotFound (exit 127, an `Output` event, one `CheckEnded`), an
  unreadable log, timeout, cancel. Add a characterization test for any
  uncovered one, and for each evidence kind of `acceptance_gaps`.
- In `acceptance_gaps` the `HumanSignOff` guard stays a guard; a passed
  holdout and a covered gate still produce no gap.
- The not-found branch's `?` on its log write (no `CheckEnded` on failure) is
  kept as is.

## Phases

- [x] Phase 1 — split both functions: `crates/greenlift-verify/src/verify/run.rs`, `crates/greenlift-verify/src/verify/settle.rs`.

## Non-goals

No change to public signatures, events or error values.

## Verification

- `cargo test -p greenlift-verify` passes with the same test count before and
  after (both counts recorded below; baseline 235 passed, 2 ignored in the lib, 1 in the other target).
- `grep -n greenspotter-size` on `run.rs` and `settle.rs` returns nothing; the heartbeat `holds-until` in `run.rs` stays.
- `cargo clippy -p greenlift-verify --all-targets` is clean with no new `#[allow]`.
- The commit gate's `greenspotter-size` no longer flags them.

## Code review

relais: backend, lang:rust (unix, tui left out: no CLI or output change)

## Decision log

- Waivers removed, not renewed: the ticket asks for the cut.
- No test for an unreadable log after a run: no portable way to make one (`deliberate`).
- The outcome assembly stayed in `run_attempt`; `admit_check`, `record_growth`, `exit_status`, `read_declared_junit`, `check_command_and_log` and a `Watch` struct were extracted instead, since the assembly needs eleven inputs.


## Observed

- `cargo test -p greenlift-verify`: 235 passed, 2 ignored, 1 passed (other target) before; 236 and 1 after. The added test is `a_defined_check_with_no_outcome_is_a_gap_and_with_one_is_not` (`check_gap`, the negated arm). Existing tests cover the other `acceptance_gaps` kinds and each `run_attempt` error path: not-found, timeout, cancel, and a spawn error other than NotFound (`a_check_that_cannot_start_still_ends_in_the_events`).
- `greenspotter-size` output is the commit gate's at the push; until then the awk line spans below are the measure.
- Line spans (awk): `run_attempt` 219 → 96, `acceptance_gaps` 117 → 41; both waiver comments deleted, the heartbeat `holds-until` kept.
- `cargo clippy -p greenlift-verify --all-targets`: clean.

## Implementation review

- implementation-review (opus): round 1 and three deltas; finally approve. Fixed: duplicate test dropped, `check_gap` test added, `Option<&Admitted>`, doc blocks kept on their tests.
- backend: approve; `drop(admitted)`, event order and `HumanSignOff` guard traced equivalent. Unreadable-log test `deliberate: no portable way to make one`.
- lang:rust: approve after delta; `admit_check<'a>` lifetime and eager `to_string` `deliberate: clippy clean, behaviour identical`.

<!-- panel: repos=relais adds=lang:rust reviewers=backend,lang:rust,tui,unix body-sha=1855b8309e3a -->
