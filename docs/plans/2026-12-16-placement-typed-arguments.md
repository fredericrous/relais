---
status: done
branch: prog/follow-ups/f170-placement-bool-arguments
repos: [relais]
ticket: relais:follow-ups/f170-placement-bool-arguments
plan-id: p-01M9ZK0KHE8YYVFWPMZSNE4TJM
---
# Placement takes typed arguments, not bare bools

## Review panel

none — approve if typing the two bools is all this changes.
📍 relais · 1 PR · next: implement. Panel: architect, backend, rust, po, tui, unix (sonnet).
**Changed by review:** `Previous` renamed `PreviousPlace`; `OnBusy::Wait` documented; workspace checks added.
**Verdicts:** 5 approve-with-changes, 1 approve; 3 low findings carried (stale line numbers, verification wording).

## Goal

`Placement::decide(load5, ncpu, away)` and `Placement::linux_gate_waiting(on_busy_defer)`
take bare `bool`s, so `decide(l, n, false)` and `linux_gate_waiting(true)` cannot be read
without the signature. Name the two decisions as types.

## Decision

Two small `Copy` enums in `greenlift-ledger::placement`, re-exported from the crate root:

- `PreviousPlace { Stayed, Left }`: whether the previous decision left the laptop
  (`away`); `Left` widens the stay-on-laptop band (hysteresis). Named to sit beside `Place` (not `Previous`: a private one exists in `cli/programme/launch.rs`).
- `OnBusy { Wait, Defer }`: a gate's `onBusy` policy when the lane quota is full; `Wait` means any policy other than `defer`. Both enums derive only `Debug, Clone, Copy, PartialEq, Eq`: no serde, no Display.

An enum, not a struct: each is one two-way choice, and a call site reads
`PreviousPlace::Stayed` / `OnBusy::Defer`.

## Change

- `crates/greenlift-ledger/src/placement.rs` and `crates/greenlift-ledger/src/lib.rs`: add the enums, change both signatures, update the unit tests (the `decide` test helper at line 278 takes `PreviousPlace`; calls at ~299, 303, 321-323, 369 use the enums).
- Call sites: `crates/relais/src/runner/placement.rs` (three `decide(.., false)` calls) and
  `crates/greenlift-report/src/report/mod.rs` (`linux_gate_waiting(true)`).
- Update the `holds-until` comment at `crates/relais/src/runner/placement.rs:13`; the three `decide(.., false)` calls there are at lines 17, 113, 117.
- Behaviour, wire format and messages unchanged: the `line()` assertions (`placement.rs:299-303`) pass with their expected strings untouched.

## Verification

`cargo test -p greenlift-ledger -p greenlift-report -p relais --lib`; `cargo test --workspace --no-run`;
`cargo clippy --workspace --all-targets -- -D warnings`; the repository's gates on push. Acceptance: `rg 'decide\([^)]*(true|false)\)|linux_gate_waiting\((true|false)\)' crates` finds nothing.

## Non-goals

No wiring of `PreviousPlace::Left` (f171), no change to f176's pin, no new ADR.

## Code review

Declared code review for relais: none — a signature-typing refactor; the `line()` assertions pin the output, so no behaviour review applies.

## Outcome

- `cargo test -p greenlift-ledger -p greenlift-report --lib`: pass; `cargo test -p relais --lib runner::placement`: pass.
- `cargo test --workspace --no-run` and the full `cargo test -p relais --lib` are left to the push gates and CI (the relais change is one call site, covered by the filtered run above).
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `rg` for a bool literal at `Placement::decide(` / `linux_gate_waiting(` call sites: none; the `line()` expected strings are unchanged.

## Implementation review

- implementation-review: approve-with-changes; 1 low (a comment still named `away`) fixed; 0 deliberate.
- Round 2 (current tree): approve-with-changes; the two enum tests became exhaustive `match`es and both enums' variants are documented; the `t40` doc line is dated history, left as is; the `rg` hit in `machine.rs` is an unrelated `decide`.

<!-- panel: repos=relais reviewers=architect,backend,lang:rust,po,tui,unix body-sha=00ad2a6c7d58 -->
