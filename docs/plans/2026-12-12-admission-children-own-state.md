---
status: done
branch: prog/relais-modularise/t30-admission-children-own-state
repos: [relais]
adrs: [ADR-0089, ADR-0040, ADR-0080]
ticket: relais:relais-modularise/t30-admission-children-own-state
plan-id: p-01M9NS2W5KRJVN9FVVDCKDTK13
---
# Admission children own their state

## Review panel
👉 **Decide:** none — approve if moving four field groups into their owner children makes a change to them touch one child.
📍 relais · 1 phase · next: Phase 1 (move, verify, F4b, land). Panel: backend, lang:rust, tui, unix (sonnet-5-5).
**Changed by review:** exact verification commands; named test accessors; set/order invariant; `DiskMeter` borrow shape.
**Verdicts:** round 1: 2 approve, 2 approve-with-changes. Round 2: 3 approve, backend approve-with-changes; 4 carried; words 348 → 493 (×1.42, verification detail); remove 0, merge 0.
📄 Full reviews: docs/plans/2026-12-12-admission-children-own-state.reviews.md

## Goal
`relais-modularise` t30: t21 hid functions behind child modules but every child still reads
the fields of `AdmissionState` directly. Move the fields only one job touches into a type
owned by that job's child, so `mod.rs` keeps what several jobs share and a change to such a
field touches one child. No behaviour change; test count stays 171.

## Non-goals
- No behaviour change, no public path change, no renamed public item.
- No test deleted or renamed (ADR-0040): same 171, same leaf names; assertions that reached a
  moved field read it through a named `#[cfg(test)]` accessor of its owner (`measured_len`, `measured_contains`, `finished_len`, `stopped_is_empty`).
- No move of `Dispatch`, `Run`, `Session`, `Lifecycle`, `Binding`, `queue`, `sessions`,
  `dispatches`, `runs`, `admitted_by_source`, `agent_lease_ttl`, `group_probe` and the group
  journal: two or more jobs read each (checked by grep over the children), so they stay in `mod.rs`.
- No edit to the map or another ticket.

## Code review
- relais: backend, lang:rust, architect (security, ops, ui omitted: a private field move with no I/O, config or interface change)

## Behaviour
Four fields leave `AdmissionState` for a type their owner defines (private fields, methods
only; `AdmissionState` holds the type, `pub(super)` so `mod.rs` can name it):
- `lifecycle.rs` `TerminalMemory` (shared by `decision`, `training`, `native`, `mod.rs`; they depend on it one way, `lifecycle` depends on none of them; confirm with `check-child-cycles.py`): `finished`, `finished_order`, `stopped`, `stopped_order`
  (the bounded FIFO of settled dispatch ids and of agents that ended unbound; each set and its order queue are updated only inside one method, so eviction cannot desynchronise them; the existing eviction test checks `finished_len`, and an existing test gains an assertion that `take_stopped` leaves no order entry; no test is added). Methods:
  `remember_finished` (`AdmissionState` keeps thin `remember_terminal`/`remember_stopped` wrappers), `is_finished`, `remember_stopped`, `take_stopped`, `has_stopped`.
  `decision`, `training`, `native` and `mod.rs` ask `is_finished` / `has_stopped`.
- `decision.rs` `DiskMeter` (`#[derive(Debug)]`): `disk_floor`, `disk_probe`, `disk_measured` (floor, probe, cache). `floor()` returns `u64` by value and `volumes_for(&mut self, paths, now)` returns an owned `Vec`, so the `shortfall` closure's `&self` borrow still compiles.
- `training.rs`: `training_started` becomes a `TrainingStarts` map type.
- `write_lease.rs` `WriteLeases`: `write_leases` and `WriteLease`; `decision` and `lifecycle`
  call `release_held_by(dispatch_id)`; `status` calls `holders()` for the snapshot.

## Verification
- Save `cargo test --workspace -- --list` before editing. `cargo test -p greenlift-admission` and `cargo test --workspace`: 171 tests before and
  after, sorted leaf names identical (`cargo test -- --list` diffed).
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`,
  `scripts/check-child-cycles.py` on `admission/` (no cycle), `scripts/check-module-cycles.py`.
- Before and after, run `cargo test -p greenlift-admission -- --list | sort > /tmp/<tag>.txt` and expect `diff before after` empty with 171 `: test` lines.
- `rg -n '\.(finished|finished_order|stopped|stopped_order|disk_floor|disk_probe|disk_measured|training_started|write_leases)\b' crates/greenlift-admission/src/admission` expects hits only inside the owner file of each field (`lifecycle.rs`, `decision.rs`, `training.rs`, `write_lease.rs`), plus `status.rs` for the `status().write_leases` snapshot field, which is a different struct.

## Phases
- [x] Phase 1: move the four fields, verify, review, land. Paths: `crates/greenlift-admission/src/admission/mod.rs`, `crates/greenlift-admission/src/admission/lifecycle.rs`, `crates/greenlift-admission/src/admission/decision.rs`, `crates/greenlift-admission/src/admission/training.rs`, `crates/greenlift-admission/src/admission/write_lease.rs`, `crates/greenlift-admission/src/admission/native.rs`, `crates/greenlift-admission/src/admission/status.rs`.

## Outcome
Observed before the push: `cargo test -p greenlift-admission` 170 passed, 1 ignored (171); `#[test]` fn names identical to origin/main (diff of sorted names); `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, `check-child-cycles.py` (CYCLES: none), `check-module-cycles.py` all exit 0; grep shows each moved field named only in its owner file; the `.write_leases` hits in `decision.rs`, `lifecycle.rs` and `status.rs` are calls of `release_held_by` and `holders()` on the `WriteLeases` type, and `group.finished` in `groups.rs` is an unrelated field. The 171-test claim is checked for `-p greenlift-admission` only: no other crate changed, and clippy over the whole workspace passes. `TrainingStarts` and `WriteLeases` reach their map as `.0` inside their owner file: deliberate, the map is confined to that file, which is what the ticket asks (reviewers' low finding on method-only access carried).

## Implementation review
- implementation-review: r1 approve-with-changes (Outcome grep claim, missing assertion, names) fixed; delta approve. opus.
- code-review backend: approve (low: assertion, fixed). lang:rust: approve-with-changes, delta approve; `.0` access `deliberate`, imports carried.
- code-review architect: approve-with-changes, delta approve; `.0` deliberate; default probe construction carried.

## Decision log
- 2026-12-12: no plan-mode approval: an afk ticket under the approved programme (ADR-0080).

## Full reviews (reference)
See the sidecar above.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=213023ac3dc6 -->
