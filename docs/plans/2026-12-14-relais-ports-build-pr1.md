---
status: active
branch: prog/arch-dep-checks/t14-pr1-ports-crate
repos: [relais]
adrs: [ADR-0056, ADR-0054]
ticket: decisions:arch-dep-checks/t14-relais-ports-build
plan-id: p-01M9SZF70428VM5ZVVQCR909C9
---
# Relais ports build, PR 1 ports crate

## Review panel

👉 **Decide:** none — approve if PR 1 may move the shared values and the error behind a new crate with the ledger re-exporting them.
📄 Full reviews: [2026-12-14-relais-ports-build-pr1.reviews.md](2026-12-14-relais-ports-build-pr1.reviews.md)
📍 relais · 1 phase · next: implement, review, land. Panel: architect, backend, rust, po, tui, unix (sonnet-5-5); codex: not installed.
**Changed by review:** dependency check fixed; flag table test; named CLI captures; `greenlift-policy` dropped; outcome and rollback.
**Verdicts:** round 1: 6 approve-with-changes; round 2 (backend): approve-with-changes, 4 carried; words 475 → 621 (×1.31, fixes exempt); remove 0, merge 0.

## Picture

```
 before                       after
 greenlift-ledger owns        greenlift-ports  (Clock, LedgerError,
  Clock, LedgerError,                           Actor, Transition, ...)
  Actor, Transition ...             ^
                               greenlift-ledger re-exports; rusqlite
                               errors enter via .db() / error::backend
```

The picture shows the shared values and the error moving down into one crate that names no storage engine.

## Goal

PR 1 of the eleven relais PRs in the decided ports rewrite (decisions `docs/plans/2026-12-13-relais-ports-rewrite.md`). It adds the `greenlift-ports` crate between `greenlift-policy` and `greenlift-admission` and moves into it, with no behaviour change: `Clock`/`SystemClock`/`FixedClock`/`now_rfc3339`, `LedgerError` (its `Sqlite` variant becomes `Backend`), and the shared values `Actor`, `RecordedVia`, `Transition`, `DecisionAnswer`, `EvidenceKind`, `RoutedBy` (with `LEGACY_ACTORS`, which `Actor` reads). `greenlift-ledger` depends on the crate and re-exports every moved name, so no consumer outside the ledger changes.

## Non-goals

- No port trait yet (PR 2a onward); no consumer switches to `greenlift_ports::` paths (PR 7).
- No `[architecture]` contract (deferred, see PR 0b).
- No schema, command-line or output change.

## Outcome and rollback

No operator-visible change. The benefit is that PR 2a onward can add port traits without rusqlite in the dependency graph. Roll back if any CLI output differs or any ledger error classifies differently from base.

## Code review

- relais: backend, lang:rust, architect, unix, tui (unix and tui seats are in the proposal, kept: the error text reaches stderr, so the check below diffs it)

## Behaviour

- `crates/greenlift-ports` depends on `greenlift-core`, `greenlift-policy`, serde, serde_json and chrono; never on `greenlift-admission`, rusqlite or libc. `greenlift-policy` is unused today and no lint enforces it, so PR 1 does not list it; the first port PR that needs it adds it.
- `LedgerError::Backend(BackendError)`: `BackendError { source: Box<dyn Error + Send + Sync>, busy, constraint, storage_full }`, the three flags read once when the ledger converts a `rusqlite::Error` (`error::backend`). The plan wrote `Backend(Box<dyn Error>)` plus flags; the struct is the same data in one place. `Display` stays `ledger: {inner}`; `is_storage_full`, `is_busy` and `is_constraint` answer from the flags.
- The orphan rule forbids `impl From<rusqlite::Error> for LedgerError` in the ledger: every `?` on a rusqlite result in `greenlift-ledger` becomes `.db()?` through a crate-private `SqlResultExt` (about 470 sites, rewritten from the compiler's own spans), and the two `map_err`/`into` sites call `error::backend`. No consumer outside the ledger matched `Sqlite`.
- Moved verbatim (move-only, `scripts/check-move-only.py`): `clock.rs`, `routed_by.rs`, and the type definitions and impls of the six values; `EvidenceKind::parse` becomes `pub` because it can no longer be `pub(super)` across crates.

## Verification

- `cargo check --workspace --all-targets` clean; `cargo test --workspace` passes with the test count of the merge base (the moved `clock` and `routed_by` tests run in `greenlift-ports`).
- A new test pins `Display` (`ledger: database or disk is full`) and `is_storage_full() == true` for a full-disk SQLite error converted by `error::backend`, in `greenlift-ledger`. A table test over `error::backend` pins the `busy`, `constraint` and `storage_full` flags for BUSY, LOCKED, a constraint violation and a full disk, and that `source()` reaches the `rusqlite::Error`. The existing busy-retry test still passes.
- `rg -n 'rusqlite|libc|greenlift-admission' crates/greenlift-ports/Cargo.toml` matches nothing; `cargo tree -p greenlift-ports -e normal,dev,build` has none of them.
- `rg 'LedgerError::Sqlite|Sqlite\(' crates` matches nothing at head; no `{:?}` of a `LedgerError` reaches user output (checked by `rg` on its call sites).
- Under `NO_COLOR=1`, a loop over the subcommands captures `relais <sub> --help`, and three failing ledger invocations (a missing ledger path, a read-only ledger, a busy database) are captured with stdout, stderr and `$?` kept apart, at base and at head; the `diff` of the captures is empty.
- `make lint` green; the `cargo test --workspace` wall time (median of 3 warm runs) is reported against base, not gated.

## Phases

- [ ] Phase 1 — the crate and the moves: `crates/greenlift-ports/**`, `crates/greenlift-ledger/**`, `Cargo.toml`, `Cargo.lock`

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=ef23fa29e642 -->
