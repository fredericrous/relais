---
status: done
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

No operator-visible change. The benefit is that PR 2a onward can add port traits that name no rusqlite type. Roll back if any CLI output differs or any ledger error classifies differently from base.

## Code review

- relais: backend, lang:rust, architect, unix, tui (unix and tui seats are in the proposal, kept: the error text reaches stderr, so the check below diffs it)

## Behaviour

- `crates/greenlift-ports` depends directly on `greenlift-core`, serde, serde_json and chrono (each with its argument in the manifest); it names no `greenlift-admission`, rusqlite or libc itself. `greenlift-core` still carries rusqlite (`storage_full`) and libc (`procs`), so the transitive graph is not clean until core splits, which is outside this plan. `greenlift-policy` is unused today and no lint enforces it, so PR 1 does not list it; the first port PR that needs it adds it.
- `LedgerError::Backend(BackendError)`: `BackendError { source: Box<dyn Error + Send + Sync>, busy, constraint, storage_full }`, the three flags read once when the ledger converts a `rusqlite::Error` (`error::backend`). The plan wrote `Backend(Box<dyn Error>)` plus flags; the struct is the same data in one place. `Display` stays `ledger: {inner}`; `is_storage_full`, `is_busy` and `is_constraint` answer from the flags.
- The orphan rule forbids `impl From<rusqlite::Error> for LedgerError` in the ledger: every `?` on a rusqlite result in `greenlift-ledger` becomes `.db()?` through a crate-private `SqlResultExt` (about 470 sites, rewritten from the compiler's own spans), and the three `map_err`/`into` sites (`lib.rs` close, `runs.rs` twice) call `error::backend`. No consumer outside the ledger matched `Sqlite`.
- Moved verbatim (move-only, `scripts/check-move-only.py`): `clock.rs`, `routed_by.rs`, and the type definitions and impls of the six values; `EvidenceKind::parse` becomes `pub` because it can no longer be `pub(super)` across crates.

## Verification

Input → expected → actual, observed before the push:

- `cargo check --workspace --all-targets` → clean → clean (warnings none after the `Deserialize` import fix).
- `cargo test -p greenlift-ledger -p greenlift-ports` → all pass → 194 + 5 passed, 0 failed (the moved `clock` and `routed_by` tests run in `greenlift-ports`; the push gate runs `cargo test --workspace`).
- A table test over `error::backend` for BUSY, BUSY_SNAPSHOT, LOCKED, CONSTRAINT, CONSTRAINT_UNIQUE, READONLY, CANTOPEN and FULL → the `busy`, `constraint` and `storage_full` flags, the `ledger: ` prefix and a `rusqlite::Error` behind the `source` field → passes; the full-disk message is pinned as `ledger: database or disk is full`. `LedgerError` has no `source()` chain, as before the move.
- `cargo test` busy-retry tests (`a_busy_refusal_lasting_60ms_is_waited_out`, the deadline test) → unchanged → pass.
- `rg -n 'rusqlite|libc|greenlift-admission' crates/greenlift-ports/Cargo.toml` → no code dependency → only comments match; the direct edges are `greenlift-core`, serde, serde_json and chrono. `greenlift-core` carries rusqlite and libc, so the transitive graph is not clean: the plan's first wording ("never rusqlite or libc") held only for direct edges, narrowed here on the implementation review's finding.
- `rg 'LedgerError::Sqlite'` over `crates` → nothing → nothing; `{:?}` of a `LedgerError` reaches no user output (the reviewers read the call sites).
- Under `NO_COLOR=1`, `relais <sub> --help` for every subcommand, and `status`, `report`, `explain nosuchrun`, `counter` against a missing state directory, a read-only one and a corrupt `ledger.db`, stdout, stderr and `$?` kept apart, base (`origin/main`) against head → empty diff → `diff -r` of 66 captures empty. A busy-database invocation was not captured: the `busy` flag is pinned by the table test.
- `scripts/check-module-cycles.py` → no cycles with `greenlift-ports` registered → "58 modules, no cycles".

## Implementation review

- implementation-review round 1: rework (dependency claim wrong through core, a `_ =>` arm, undocumented manifest dependencies); all fixed. Delta: approve-with-changes, its one low finding (this line) fixed. Clippy's `needless_question_mark` then rewrote 20 `Ok(x.db()?)` sites to `x.db()` (mechanical, no behaviour change).
- code-review profiles round 1: backend, lang:rust, architect approve-with-changes; unix, tui approve. Kept as `deliberate: no source() chain, the same as before the move`, with `BackendError` three flags and `non_exhaustive` carried to the first consumer PR. Delta: backend, rust, architect approve. Fixed: extended-code rows, doc wording, exhaustive match.

## Decision log

- 2026-12-14 — the ports crate's direct edges are checked, not its transitive graph, because `greenlift-core` carries rusqlite and libc and splitting core is outside the parent plan; the agent decided (programme drive).
- 2026-12-14 — `BackendError` is a struct with three flags rather than `Backend(Box<dyn Error>)`; an enum of kinds was considered by the Rust reviewer and left, because the three tests are read independently by callers.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=ef23fa29e642 -->
