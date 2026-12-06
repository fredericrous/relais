---
status: active
branch: prog/relais-modularise/t13-crate-admission
repos: [relais]
adrs: [ADR-0075, ADR-0076, ADR-0040, ADR-0089, ADR-0080]
ticket: relais:relais-modularise/t13-crate-admission
plan-id: p-01M9524EMPFST895ZF072DJT6H
---
# Cut the greenlift-admission crate

## Review panel
👉 **Decide:** none: approve if admission, workspace and holdout form the next layer above policy, and the cut need not speed up rebuilds by itself.
📍 relais · 1 phase · 1 release · next: Phase 1 (move, repoint, F4b, land). Panel: architect, backend, lang:python, lang:rust, po, tui, unix (all sonnet-5-5); codex: not installed.
**Changed by review:** `unix` seated for code review; the `fetch_count` seam is `pub`, with `default = []`; a release-graph check that `testing` is off, and gate negatives on a temp copy.
**Verdicts:** round 1: 2 approve, 5 approve-with-changes. Round 2: 4 approve, 3 approve-with-changes, none high. 6 carried; words 1168 → 1382 (×1.18); remove 0, merge 0.
📄 Full reviews: docs/plans/2026-12-06-cut-greenlift-admission-crate.reviews.md

## Picture
```
 relais (binary: ledger, verify, runner, coordinator, ...)
        |                 |              |
        v                 |              |
 greenlift-admission      |              |   admission, workspace, holdout
        |        \        |              |
        |         v       v              |
        |      greenlift-policy          |   policy, catalog, tooling, ...
        v              |                 v
 greenlift-core (ids, contract, procs, git, ...)
```
The binary reaches the host-scheduling and workspace layer through the new member; that layer reaches policy and core. Nothing flows back up.

## Goal
`relais-modularise` t13 (t02 row 3): move `admission` (with `native` and
`orphan`), `workspace` (with `inplace` and `reuse`) and `holdout` (with
`confirmation`, `discovery` and `fingerprint`) out of `crates/relais` into a
new workspace member `crates/greenlift-admission`. Its member dependencies
are `greenlift-core` and `greenlift-policy` only. The binary and its tests
reach the moved modules by `greenlift_admission::<module>`, with the module
paths kept (`greenlift_admission::admission::LocalGate`), as t08 and t09 did.
The `HeavyLocal` count cap is already gone (t11), so nothing of it crosses.

## Non-goals
- No behaviour change and no file split. Files over 700 lines are separate
  stories.
- No rename of the tool, the binary or `relais.toml`.
- No later cut (`ledger`, `routing`, ...) and no re-export shim.
- No test deleted, consolidated or converted. Tests move with their module,
  under the same names (ADR-0040).
- No edit to the programme map or to another ticket: the map's Decisions
  list is built from this ticket's `gist:` line.

## Code review
- relais: backend, lang:rust, architect, unix (the moved workspace/inplace, workspace/mod and holdout/fingerprint carry cfg(unix) arms; tui and po left out: no message, help, flag or contract change)

## Behaviour
Nothing a person types or reads changes: messages, help and flags stay as
they are. The one visible difference is that a panic in a moved module names
`crates/greenlift-admission/src/...`.

`cargo build -p greenlift-admission` builds the crate alone, `publish =
false`. Its normal dependencies, each with a one-line argument in the
manifest as core's and policy's have: greenlift-core and greenlift-policy
(no features), serde, serde_json, chrono, toml (holdout's store
declaration) and globset (workspace reuse inputs). Every one is a version
relais already compiles, so `Cargo.lock` only gains the new package and
edits relais's dependency list. Its dev-dependency is greenlift-core with
`testing` when the moved tests need `test_support` (`cargo check` decides).

The seams, handled on purpose:
- **Visibility.** Items that were `pub(crate)` and are used across the new
  boundary become `pub`. t01 names eight `admission` items `coordinator`
  uses (`SharedSeat`, `SpendBooked`, `track_shared_spend`,
  `take_spend_journal`, `shared_seats`, `has_dispatch`, `unclaim`,
  `revoke_grant`); `holdout` has eight `pub(crate)` items more. The list is
  found by looping `cargo check --workspace --all-targets` until clean,
  never by grep, and the Outcome lists each widened item. Nothing is widened
  beyond what `cargo check` forces.
- **The holdout fetch counter.** relais's `runner/tests/holdouts.rs` reads
  `crate::holdout::tests::fetch_count`, a `cfg(test)` counter that
  `holdout`'s `ls_remote` and fetch paths record into. Under the new crate
  relais's tests do not compile it with `cfg(test)`, so the counter moves
  out of `holdout`'s test module into its own file,
  `holdout/fetch_count.rs`, declared under `cfg(any(test, feature =
  "testing"))`, with the module and its four functions `pub` (a `pub(crate)` one warns `dead_code` under `testing` and fails clippy), and both record call sites take the same `cfg` and call `fetch_count::…` directly (no `tests::` hop). Moved tests that named `super::tests::fetch_count` are repointed. The new
  crate gets a `testing` feature (empty, as core's, `default = []`), enabled only from
  relais's `[dev-dependencies]`, which the module gate already enforces. The
  production line count of `holdout.rs` does not grow.
- **The upward test tie.** Two `admission` tests build a `LocalGate` with
  `crate::ledger::now_rfc3339`; `ledger` sits above the new crate. They get
  a test-local `fn now_rfc3339() -> String { chrono::Utc::now().to_rfc3339() }`,
  the same format as ledger's `SystemClock`. The tests keep their names and
  assertions.
- **The module gate.** `scripts/check-module-cycles.py` adds
  `greenlift-admission` to `MEMBERS` and names it in its docstring and
  comment, and says the graph is intra-crate (cross-crate order is Cargo's). The module count (by top-level module name, `len(graph)`) prints the same before and after the cut; the new crate's `lib.rs` is a root stem and no moved name stays under relais.
- **Dependencies of relais.** A dependency is removed from relais only when
  `cargo check --workspace --all-targets` is clean without it (`globset`
  and `toml` stay: other relais modules use them).
- **Platform code.** `workspace/inplace.rs`, `workspace/mod.rs` and
  `holdout/fingerprint.rs` carry `cfg(unix)` / `cfg(not(unix))` arms and no
  `windows-sys` call, so the new crate needs no target dependency. When a
  Windows target is installed, `cargo check -p greenlift-admission --target
  <it>` runs; otherwise the Windows leg of `.github/workflows/ci.yaml` is the check.
- **Path line.** Done in this ticket session, not a relais run: the change
  edits `Cargo.lock`, which a relais run holds for the person's sign-off
  (t11), and an afk drive has no person to sign.

## Phases
- [ ] Phase 1: move, repoint and close the ticket. Paths: `crates/greenlift-admission/**`, `crates/relais/src/**`, `crates/relais/tests/**`, `crates/relais/Cargo.toml`, `Cargo.toml`, `Cargo.lock`, `scripts/check-module-cycles.py`, `docs/programmes/relais-modularise/t13-crate-admission.md`, plus comment-only edits wherever a path names a moved file.

## Decision log
- 2026-12-06: DEVIATION from t13's "one commit per concern", as in t08 and
  t09. One code commit holds both the move and the repointed callers: each
  pre-commit run is the full test suite (about 26 minutes) and a shim-only
  middle commit is a state nobody keeps. The PR body separates the `git mv`
  from the repoint edits, and the Resolution records the deviation.
- 2026-12-06: rollback is one `git revert` of the single code commit; it restores `Cargo.lock` with it.
- 2026-12-06: no plan-mode approval. This is an afk ticket under the
  approved programme (ADR-0080); the panel's recorded verdict is the audit
  record.

## Verification
- `cargo build -p greenlift-admission` builds alone, and
  `cargo test -p greenlift-admission` passes when run alone (a
  workspace-wide run can hide a missing `testing` feature through feature
  unification). `cargo tree -p greenlift-admission --depth 1 -e normal`
  shows only the listed dependencies, and no crate above it.
- `cargo check --workspace --all-targets`,
  `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo fmt --check` are clean.
- The repoint landed: `cargo check` is the authority, and
  `grep -rE '(crate|relais)::(admission|workspace|holdout)\b'` plus the
  grouped `(crate|relais)::\{[^}]*\b(admission|workspace|holdout)\b` over
  relais's `src` and `tests` find no hit. `cargo doc --workspace --no-deps`
  reports no more unresolved links than before the cut.
- No test lost: `cargo test --workspace -- --list` on `origin/main` and on
  this tree list the same test names once the crate prefix is stripped,
  the moved ones under the new crate's path; the full `cargo test` at the root (the gate) passes with 0 failed.
  Known load flakes (`timeout_rerun` `BudgetExhausted`, the plugin suite's
  5000 ms timeout) are named, rerun alone, and not counted against the
  repair budget.
- The fetch counter works across the crate: `runner::tests::holdouts`
  passes 3 times in a row at default parallelism (the counter stays keyed or
  thread-local as today, not a bare shared static), and a planted removal of
  one `record` call makes it fail.
- `python3 scripts/check-module-cycles.py` exits 0 with the same module
  count; a `features = ["testing"]` on relais's normal greenlift-admission
  entry exits 1, and so does dropping the new member from `MEMBERS`; each
  diagnostic is on stderr with stdout empty. Both run on a temporary copy
  of the tree, never the live manifests; no committed test is added.
- `cargo tree -p relais -e features --edges normal` (release graph) shows no `testing` feature on greenlift-admission.
- Smoke: `relais --help` is byte-identical to `origin/main`'s.
- `git diff -M --stat` shows the moved files as renames; `Cargo.lock`'s diff
  adds the new package and touches relais's dependency list only.
- `grep -rnE 'module_path!|file!\(\)|type_name' crates/greenlift-admission/src` finds no use that reaches output; each hit is listed.
- Files over 700 non-blank production lines among the moved ones are listed
  with their counts in t13's Resolution (`admission/mod.rs` and others t01
  lists); none grows.
- One-line-edit rebuild (`cargo build -p relais --tests`, 3 samples each) in
  `verify/mod.rs` and `runner/mod.rs` with t01's method on the committed
  tree. Files are copied aside and back, never restored with `git checkout
  --`. `greengate slots` and the load are recorded before each set. Compared
  with the 19 s quiet baseline and the 10 s target. With no quiet window,
  the result is "not met at load", recorded in t13's Resolution, and the
  report names t18 for the quiet re-measure. The expectation is a rebuild
  below the 19 s baseline; a load-run result that is not lower is reported
  to the driver as a finding, with the reason.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:python,lang:rust,po,tui,unix body-sha=db154754d162 -->
