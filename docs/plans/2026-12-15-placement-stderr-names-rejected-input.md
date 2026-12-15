---
status: done
branch: prog/follow-ups/f168-place-stderr-names-wrong-input
repos: [relais]
ticket: relais:follow-ups/f168-place-stderr-names-wrong-input
plan-id: p-01M9WPBG0NMEKDXQKZQAAJAN1R
---
# The placement stderr line names the rejected input

## Review panel

👉 **Decide:** none — approve if naming the rejected input, with "unreadable" kept, is all the ticket needs.
📍 relais · 1 phase · next: Phase 1. Panel: backend, rust, tui, unix (sonnet).
**Changed by review:** a pure `unreadable_notice` asserted on its full text; a `decide`-agreement test over a grid; infinity cases.
**Verdicts:** 3 approve, 1 approve-with-changes (tui, carried: state `unreadable_notice` calls `rejected_input`); words 134 → 262.

## Picture

```
load5 None | NaN | inf | <0   -> "load average unreadable"
load5 ok, ncpu None | 0       -> "cpu count unreadable"
```

The picture shows which input name the stderr line prints for each rejected case.

## Goal

When `record_placement` cannot decide, the one stderr line names the input
that was rejected: the load average when it is missing, NaN, infinite or
negative; the cpu count when it is missing or 0.

## Phases

- `crates/relais/src/runner/placement.rs`: a `rejected_input(load5)` helper
  picks the name by the rule `Placement::decide` applies (load average when
  `load5` is `None`, non-finite or negative; else the cpu count); the
  stderr line uses it.
  A pure `unreadable_notice(load5)` builds the line. Its tests in
  `crates/relais/src/runner/placement.rs`: `None`, NaN, infinity and a
  negative load name the load average; a usable load names the cpu count
  (the `ncpu` missing or 0 case), both asserted on the full line. An
  agreement test runs `Placement::decide` over a grid of loads and cpu
  counts and checks that whenever it answers `None` the name is the input
  it rejected. With both inputs bad, the load average is named: one name
  per line, accepted.

## Verification

- `cargo test -p relais placement` on `crates/relais/src/runner/placement.rs`: the new tests pass; `cargo clippy -p relais --all-targets -- -D warnings` and `cargo fmt --check` are clean.

## Non-goals

A closed stderr making `eprintln!` panic is pre-existing and out of scope. No change to `crates/greenlift-core/src/procs.rs`, `Placement::decide` or the message's wording.

## Code review

relais: none — one stderr message in one function.


## Observed verification

- `unreadable_notice(Some(NaN))` → "relais: placement not recorded: load average unreadable; run continues" → asserted equal: pass.
- `unreadable_notice(Some(1.0))` (ncpu missing or 0) → "... cpu count unreadable; run continues" → asserted equal: pass.
- The agreement test over 7 loads x 3 cpu counts: pass. `cargo test -p relais --lib placement`: 5 passed; clippy `-D warnings` and `cargo fmt --check` clean.

## Implementation review

- implementation-review: approve-with-changes; the Verification wording is fixed above, the status set to done; `deliberate`: no feature owns preflight placement (advisory drift). 61k tokens, 30 s.

## Full reviews (reference)

round 1: backend, rust, tui, unix approve-with-changes (all applied except carried items). Round 2: backend, rust, unix approve; tui approve-with-changes, low items carried into implementation.

<!-- panel: repos=relais reviewers=backend,language,tui,unix body-sha=e0fbd25d4f78 -->
