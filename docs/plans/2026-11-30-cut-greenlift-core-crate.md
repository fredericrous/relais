---
status: done
plan-id: p-01M8MZABMWKS4FFF42NTGW1M5F
branch: prog/relais-modularise/t08-crate-core
repos: [relais]
adrs: [ADR-0075, ADR-0076, ADR-0056]
---
# Cut the greenlift-core crate

## Review panel
👉 **Decide:** none: approve if the cut is the structural base for t09-t17 and need not speed rebuilds by itself.
📍 relais · 1 phase · 1 release · next: Phase 1 (commit, F4b review, push, PR). Panel: architect, backend, lang:python, lang:rust, po, tui, unix (all sonnet-5-5); codex: not installed.
**Changed by review:** verification gained the release-binary, mutation, old-path and moved-file diff checks; Phase 2 folded into Phase 1; `publish = false`.
**Verdicts:** 7 approve-with-changes in round 1; round 2: 1 approve, 6 approve-with-changes, 1 high (unix: "no Windows PR job") rejected because `ci.yaml`'s `test` job has a Windows leg on a PR that touches platform code or carries `full-ci`, so the PR carries `full-ci`; 9 medium or low carried; words 567 → 823 (×1.45, observed results and accepted checks).
📄 Full reviews: docs/plans/2026-11-30-cut-greenlift-core-crate.reviews.md

## Picture
```
 relais (binary, upper layers)
        |  depends on
        v
 greenlift-core (ids, contract,
   procs, protocol, ...)
```
The binary crate reaches the moved lowest layer through the new member; nothing flows back.

## Goal
`relais-modularise` t08 (t02 row 1): move the lowest layer of `crates/relais`
(`acceptance`, `contract`, `disk`, `fsclone`, `fsutil`, `git`, `homeprint`,
`ids`, `lifecycle`, `money`, `native`, `orchestration`, `paths`, `procs`,
`protocol`, `rng`, `storage_full`, `task_labels`, `units`, and `test_support`)
into a new workspace member `crates/greenlift-core` that depends on no other
member. The binary and its tests reach the moved modules by `greenlift_core::`.
This is also the first cut: it adds the second workspace member the later cuts reuse.

## Non-goals
- No behaviour change, no file split (files over 700 lines are separate stories).
- No rename of the tool, the binary or `relais.toml` (t04: one window later).
- No later cut (`policy`, `admission`, ...), and no re-export shim left behind.

## Code review
- relais: backend, lang:rust, architect, unix (tui left out: no output change; lang:python left out: one script edit, run in Verification)

## Behaviour
Nothing a person types or reads changes (messages, help, flags); the one visible difference is that a panic in a moved module names `crates/greenlift-core/src/...` instead of `crates/relais/src/...`. `cargo build -p greenlift-core` builds alone; the
workspace builds and its tests pass; `cargo tree -p greenlift-core` lists only
serde, serde_json, sha2, globset, chrono, rusqlite, libc (unix) and windows-sys
(windows); proptest is a dev-dependency only. The crate sets `publish = false`. Three consequences of the seam are handled on purpose:
- Items that were `pub(crate)` and are used across the new boundary become `pub`; the Outcome lists each one, and no re-export is added.
- Test-only helpers that crates above need (`storage_full::failpoint`,
  `procs::open_test_pty`, `procs::take_terminal_on_spawn`) compile under
  `cfg(any(test, feature = "testing"))`; relais enables `testing` only as a
  dev-dependency, so a release build carries no failure injection (the workspace uses resolver 2).
- `scripts/check-module-cycles.py` scans both crates' `src`, names the crate in each failure and fails when a root is missing or empty, so the purity and
  platform-API claims for the moved modules are not dropped silently; the
  ledger arm-boundary test reads the contract tree in its new place.

## Phases
- [x] Phase 1 — move, repoint and close the ticket: `crates/greenlift-core/**`, `crates/relais/src/**`, `crates/relais/tests/**`, `crates/relais/Cargo.toml`, `Cargo.toml`, `Cargo.lock`, `scripts/check-module-cycles.py`, `docs/programmes/relais-modularise/t08-crate-core.md`, `docs/programmes/relais-modularise/map.md`, `docs/programmes/relais-modularise/t18-quiet-rebuild-remeasure.md`, `docs/programmes/relais-modularise/t19-fetch-count-to-relais.md`, `claude-plugin/hooks/{decide,guards,learning}.ts` (comments)

## Decision log
- 2026-11-30 — DEVIATION from t08's "one commit per concern": one code commit holds the move and the repointed callers, because each pre-commit run is the full test suite (about 26 minutes) and a shim-only commit would be a state nobody keeps. The PR body separates the `git mv` from the repoint edits, and the ticket's Resolution records the deviation.

## Verification
- `cargo build -p greenlift-core` → builds alone → built. `cargo tree -p greenlift-core --depth 1` → only the listed dependencies → chrono, globset, libc, rusqlite, serde, serde_json, sha2; dev: proptest.
- `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check` → clean → clean.
- `python3 scripts/check-module-cycles.py` → exit 0, 55 modules → ok. Mutation: `use std::fs` planted in core `money.rs` and `libc::` in `git.rs` → exit 1 naming `greenlift-core/money.rs` and `greenlift-core/git.rs`; a root pointed at a missing directory → exit 1; reverted → exit 0 → all observed.
- `cargo tree -p relais -e normal,features -i greenlift-core` → no `testing` feature on the normal edge → observed; `strings target/debug/relais | grep -c failpoint` on a plain `cargo build -p relais` → 0.
- `git diff -M --numstat` of the moved `procs.rs`, `fsutil.rs`, `fsclone.rs` → only visibility and cfg edits → 5/5, 3/3 and 0/0 changed lines; `grep -rE 'crates/relais/src/(moved modules)' crates/relais scripts relais.toml` → no hits; `build.rs` embeds only `claude-plugin`.
- `cargo check -p greenlift-core --target x86_64-pc-windows-msvc` → not runnable on this host (bundled sqlite C build needs an MSVC toolchain; relais has the same limit); the CI platform job covers the `cfg(windows)` arms.
- `cargo test --workspace` → exit 0: 3355 passed, 0 failed, 5 ignored over 9 suites, at the pre-commit gate on the final tree (the first cut had 2 failures, a moved fixture string and the arm-boundary source path, both fixed).
- One-line-edit rebuild (`cargo build -p relais --tests`, 3 samples) → `verify/mod.rs` 24.0, 23.9, 25.1 s; `runner/mod.rs` 22.9, 23.3, 24.6 s at load about 10 with one other slot holder (a second set at load 5 to 7: `verify/mod.rs` 23.1, 25.7, 26.8 s, `runner/mod.rs` 21.4, 20.5, 21.2 s, `greenlift-core/src/ids.rs` 20.6, 21.1, 20.9 s): not the ticket's quiet-host condition. Baseline 19 s quiet, target 10 s: NOT met at load. Re-measure with `greengate slots` showing no holder and record pass or fail in Outcome; this cut is structural and is not expected to reach 10 s (the `verify` cut, t16, is).
- Files over 700 non-blank production lines in core: `procs.rs` 1622, `contract/mod.rs` 1270, `protocol.rs` 925, `homeprint.rs` 822: kept as they were, none grew; they are among t02's 56 over 700, each its own file-split story.

## Outcome
Shipped: `greenlift-core` holds the 19 modules and `test_support`; relais reaches them as `greenlift_core::`; no shim; `cargo test --workspace` 3355 passed, 0 failed. Not met: the rebuild after a one-line edit is 20.9 to 26.8 s on a host that was never quiet (other sessions held slots), against a 19 s quiet baseline and the 10 s target; this cut is structural and `verify` (t16) is the cut expected to shorten the loop. [t18] re-measures on a quiet host.
Rollback signal: take the quiet-host rebuild as the median of 3 samples; above 21 s, a follow-up and a regression line in the map; the cut stays, it is the base of t09 to t17.
Widened `pub(crate)` to `pub` (nine): `contract::scope::{scope_could_touch, scope_contained_in}`, `fsutil::{write_atomic, ensure_private_dir, append_private_line}`, `paths::resolve_home`, `procs::{open_test_pty, take_terminal_on_spawn, try_acquire_private}`, `test_support::unique_suffix`; found with `git show origin/main:crates/relais/src/<file> | grep pub\(crate\)` per moved file.
Surprises: the module gate only read `relais/src` and would have dropped the moved modules silently; `cfg(test)` helpers the crate above uses needed a feature; one `git checkout -- <file>` in a timing loop reverted uncommitted repoints (copy the file aside instead).
Windows: no PR job builds `cfg(windows)` locally; the PR carries `full-ci` and merges when that leg is green.

## Implementation review
- implementation-review (opus): round 1 approve-with-changes (1 blocking dependency arguments, 2 high records), fixed in `137a26988`; delta approve-with-changes on the plan records only, written here; 36 candidates ruled fine.
- backend, lang:rust, unix: round 1 approve-with-changes, delta approve; the line-based `features` check only sees the inline manifest form: deliberate, it is the form this manifest uses, and the script's docstring says what it checks.
- architect: round 1 approve-with-changes (fetch_count in core, test_support ungated); test_support gated; fetch_count deliberate, filed as t19, which blocks t13 by ordering.
- unix finding 1 of plan round 2 (no Windows PR job) rejected: `ci.yaml`'s `test` job has a Windows leg on a PR touching platform code or labelled `full-ci`.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:python,lang:rust,po,tui,unix body-sha=1cde8f984921 -->
