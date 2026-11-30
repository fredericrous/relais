---
status: done
branch: prog/relais-modularise/t09-crate-policy
repos: [relais]
adrs: [ADR-0075, ADR-0076, ADR-0040, ADR-0089]
plan-id: p-01M8N6TA5BDWFTX3X9XSGFKY16
---
# Cut the greenlift-policy crate

## Review panel
👉 **Decide:** none: approve if the policy layer is the next structural base for t10-t17 and need not speed rebuilds by itself.
📍 relais · 1 phase · 1 release · next: Phase 1 (move, repoint, F4b review, land). Panel: architect, backend, lang:python, lang:rust, po, tui, unix (all sonnet-5-5); codex: not installed.
**Changed by review:** both admission tests move whole (no split); greenlift-policy gains a `testing` dev-dep and a standalone test run; the gate parses manifests with tomllib.
**Verdicts:** round 1 7 approve-with-changes; round 2 3 approve, 4 approve-with-changes (no high); 8 carried into implementation; words 912 → 1286 (×1.41, exempt fixes); remove 0, merge 0.
📄 Full reviews: docs/plans/2026-11-30-cut-greenlift-policy-crate.reviews.md

## Picture
```
 relais (binary, upper layers)
        |            |
        v            |
 greenlift-policy    |   policy, catalog, outcome, tooling, backend
        |            |
        v            v
 greenlift-core (ids, contract, procs, ...)
```
The binary reaches the policy layer through the new member, and the policy layer reaches core. Nothing flows back up.

## Goal
`relais-modularise` t09 (t02 row 2): move `policy` (with `budgets` and
`recipe`), `catalog`, `outcome`, `tooling` and `backend` out of
`crates/relais` into a new workspace member `crates/greenlift-policy`. Its
only member dependency is `greenlift-core`. The binary and its tests reach
the moved modules by `greenlift_policy::<module>`, with the module paths kept
(`greenlift_policy::policy::RepoPolicy`), as t08 did for core.

## Non-goals
- No behaviour change and no file split. Files over 700 lines are separate
  stories.
- No rename of the tool, the binary or `relais.toml` (t04 sets one window
  for that later).
- No later cut (`admission`, `ledger`, ...) and no re-export shim.
- No test deleted. Tests move with their module, under the same names
  (ADR-0040 asks for mutation evidence only when tests are deleted,
  consolidated or converted).

## Code review
- relais: backend, lang:rust, architect, unix (tui and po left out: no message, help, flag or contract change; lang:python left out: the gate-script edit is exercised by the planted mutations in Verification)

## Behaviour
Nothing a person types or reads changes: messages, help and flags stay as
they are. The one visible difference is that a panic in a moved module names
`crates/greenlift-policy/src/...`.

`cargo build -p greenlift-policy` builds the crate alone. Its normal
dependencies are only serde, serde_json, toml, toml_edit, chrono and
greenlift-core (no features). Its one dev-dependency is greenlift-core with
`features = ["testing"]`, because the moved `tooling` tests call
`test_support::temp_dir`. Every dependency carries a one-line argument in
the manifest, as core's does. The crate sets `publish = false`.

The seams are handled on purpose:
- **Visibility.** Items that were `pub(crate)` and are used across the new
  boundary become `pub`. The survey found four: `policy::TOPO_KEY`,
  `policy::Bound` (with its `budgets` re-export), `tooling::default_bin`
  and `tooling::exists_in_any_form`. The list is found by looping
  `cargo check --workspace --all-targets` until it is clean, not by grep,
  and the Outcome lists each one, with one line saying why it belongs to
  the policy layer. No item is widened beyond what `cargo check` forces. A
  `cfg(test)` item that relais's tests reach gets a `testing` feature on
  greenlift-policy, compiled under `cfg(any(test, feature = "testing"))`
  and enabled only from relais's dev-dependencies, as t08 did. None is
  expected.
- **The one upward test tie.** Two `policy` tests deserialize
  `admission::DispatchRequest`, which stays in relais. Both move whole and
  unchanged into `admission`'s tests, under their names:
  `the_heavy_lease_fields_are_additive_and_unwritten_when_unset` and
  `a_request_without_a_disk_ask_is_written_without_one_and_an_old_one_parses`.
  Nothing is split, so no test is converted (ADR-0040).
- **Help fixtures.** `tests/fixtures/help/*.txt` moves to
  `crates/greenlift-policy/tests/fixtures/help/`, since `catalog` parses
  them. relais's `adapter/claude.rs` and `doctor/mod.rs` tests repoint
  their `include_str!` paths down into the lower crate, so the lower crate
  never reads the upper one's files.
- **The live-policy pin.** `include_str!("../../../../relais.toml")`
  resolves from the same depth, so the pinned policy-hash test passes
  unchanged.
- **The module gate.** `scripts/check-module-cycles.py` adds
  `crates/greenlift-policy/src` as a third root, and its docstring and
  `SRCS` comment name all three. Its feature check moves from a line scan
  of relais's manifest to every member's manifest, parsed with `tomllib`
  (CI and this Mac run Python 3.11 or later). A `greenlift-*` entry with
  `features`, inline or in table form, fails when it sits in
  `[dependencies]` or a `[target.*.dependencies]`. The message names that
  member's manifest. `[dev-dependencies]` is exempt, because that is where
  `testing` is enabled. An unreadable or unparsable member manifest fails
  with a stderr line and exit 1, never a traceback. `catalog`, `outcome`
  and `policy` keep their purity claims.
- **Dependencies.** `toml_edit` stays in relais (`learn/envelope.rs`,
  `router/mod.rs` and `trust.rs` use it) and is added to greenlift-policy.
  A dependency is removed from relais only when `cargo check --workspace
  --all-targets` is clean without it.

## Phases
- [x] Phase 1: move, repoint and close the ticket. Paths: `crates/greenlift-policy/**`, `crates/relais/src/**`, `crates/relais/tests/**`, `crates/relais/Cargo.toml`, `Cargo.toml`, `Cargo.lock`, `scripts/check-module-cycles.py`, `docs/programmes/relais-modularise/{t09-crate-policy,map,t18-quiet-rebuild-remeasure}.md`, plus comment-only edits wherever a path names a moved file.

## Decision log
- 2026-11-30: DEVIATION from t09's "one commit per concern". One code commit
  holds both the move and the repointed callers, as in t08. Each pre-commit
  run is the full test suite (about 26 minutes), and a shim-only commit
  would be a state nobody keeps. The commit runs in the background with
  its log in a named file. The PR body separates the `git mv` from the
  repoint edits, and the ticket's Resolution records the deviation.
- 2026-11-30: no plan-mode approval. This is an afk ticket under the
  approved programme (ADR-0080), so the panel's recorded verdict is the
  audit record.

## Verification
- `cargo build -p greenlift-policy` builds alone, and
  `cargo test -p greenlift-policy` passes when run alone (a workspace-wide
  run can hide a missing `testing` feature through feature unification).
  `cargo tree -p greenlift-policy --depth 1 -e normal` shows only the
  listed dependencies.
- `cargo check --workspace --all-targets`,
  `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo fmt --check` are clean.
- The repoint landed. `cargo check` is the authority, and two cross-checks
  back it:
  - `! grep -rE '(crate|relais)::(policy|catalog|outcome|tooling|backend)\b'`
    and the grouped form `(crate|relais)::\{[^}]*\b(policy|catalog|outcome|tooling|backend)\b`
    over relais's `src` and `tests` exit 0, meaning no hit;
  - `cargo doc --workspace --no-deps` reports no more unresolved links than
    the 5 counted before the cut.
- `python3 scripts/check-module-cycles.py` exits 0.
  - Mutations. Each exit status is read directly, never through a pipe.
    Each stderr names the file or manifest and ends with the
    `N architecture problem(s)` line.
    - `use std::fs` planted in the moved `outcome.rs` gives exit 1 naming
      `greenlift-policy/outcome.rs`.
    - `std::env` in `policy/recipe.rs` gives exit 1.
    - `features = ["testing"]` on greenlift-policy's `[dependencies]`
      entry gives exit 1 naming `crates/greenlift-policy/Cargo.toml`. The
      `[dependencies.greenlift-core]` table form does the same.
    - The same key under `[dev-dependencies]` exits 0.
    - A renamed `greenlift-policy/src` root gives exit 1.
  - With all of them reverted, it exits 0 with the same module count as
    before the cut.
- `git diff -M --stat` shows the five modules as renames.
- `cargo test` at the workspace root (the gate's command) passes exactly
  `origin/main`'s count, with 0 failed and the same ignored count. Each
  count is the sum of every `test result:` line; the baseline is t08's
  3355 passed and 5 ignored, on the same `origin/main`. The two moved
  `admission` tests pass under their names.
- `tooling.rs` has `cfg!(windows)` arms, so `ci-platform-touched.sh`
  classifies the PR as platform code and its Windows leg runs. The merge
  waits for that leg.
- One-line-edit rebuild (`cargo build -p relais --tests`, 3 samples each)
  in `verify/mod.rs` and `runner/mod.rs`, using t01's method on the
  committed tree. Files are copied aside and back, never restored with
  `git checkout --`. `greengate slots` and load are recorded before each
  set. The figures to compare against are the t01 baseline (19 s quiet),
  the 10 s target and t08's rollback line (a quiet median above 21 s gets
  a follow-up and a regression line in the map; the cut stays as the base
  of t10-t17). This cut is not expected to reach 10 s on its own.
  `cargo`'s `Compiling` lines after the `verify/mod.rs` edit show that
  greenlift-policy is not rebuilt. If no quiet window comes, the result is
  "not met at load", and t18 (due 2026-12-02) is extended to re-measure
  the post-t09 tree.
- Files over 700 non-blank production lines among the moved ones are
  listed with their counts. `policy/mod.rs` is expected (t01 lists it),
  and none grows.

## Outcome
Shipped: `greenlift-policy` holds `policy` (with `budgets` and `recipe`), `catalog`, `outcome`, `tooling` and `backend`, plus the help fixtures. relais reaches them as `greenlift_policy::`, with no shim. The full rows are in the t09 Resolution (`docs/programmes/relais-modularise/t09-crate-policy.md`).

Observed, one row each (input → expected → actual):
- Tests: `cargo test` at the root → the base count → 3355 passed, 0 failed, 5 ignored over 11 suites. Base: `origin/main`'s code tree (`*.rs`, `*.toml`, `Cargo.lock`) has no diff from t08's tested tip, so its 3355/0/5 stands. `cargo test -p greenlift-policy` alone → passes → 151 passed. The two `admission` tests pass under their names.
- Build: `cargo build -p greenlift-policy` builds alone.
- Dependencies: `cargo tree -p greenlift-policy --depth 1 -e normal` → chrono, greenlift-core, serde, serde_json, toml, toml_edit. dev: greenlift-core.
- Lints: clippy `-D warnings` and fmt are clean.
- Repoint greps: both exit 1 (no hit), and the positive control on `origin/main`'s `context/mod.rs` exits 0.
- Rustdoc: 5 unresolved links, before and after.
- Renames: `git diff -M` shows 100% for `backend`, `catalog`, `outcome`, `recipe` and the fixtures; `budgets` and `tooling` are 99% (visibility); `policy/mod.rs` is 98% (the two tests moved out).
- Module gate: exit 0 with 55 modules, as before.
  - These fail with exit 1, a stderr message naming the file and empty stdout, plus the `N architecture problem(s)` trailer:
    - `std::fs` in `outcome.rs`;
    - `std::env` in `recipe.rs`;
    - `features` on greenlift-policy's normal entry, inline, table and `[target.'cfg(unix)'.dependencies]`.
  - These fail with exit 1 and one stderr line, no trailer and no traceback, because a `LayoutProblem` returns early:
    - an unparsable manifest;
    - a renamed root;
    - a workspace member missing from `MEMBERS` (added at review, `3a865c459`).
  - The plan text expected a `crates/` prefix and a trailer on every path. The gate names `greenlift-policy/Cargo.toml` without the prefix and prints no trailer on layout faults (deliberate, the gate's existing contract).
  - The dev-dependency form exits 0.
- CLI: `relais --version` → `relais 0.97.0`; `relais --no-such-flag` → exit 2 with the clap error.
- Made `pub`, the four `cargo check` forced. These are the policy layer's own probe and budget vocabulary:
  - `policy::TOPO_KEY`: the greentopo integration key, read by `context` and the runner preflight;
  - `policy::Bound`: the budget bound kind that `verify/heavy` reports;
  - `tooling::default_bin`: an integration's default program, for `context`, `verify`, `runner` and `doctor`;
  - `tooling::exists_in_any_form`: the PATH probe `context` uses.
- Files over 700 non-blank production lines: `policy/mod.rs` 2787, the same as before (t01 lists it). Every other moved file is under 700 and unchanged.
- Rebuild after a one-line edit (`cargo build -p relais --tests`, 3 samples), at load 11 to 13 with 3 of 3 slots held → NOT met against the 19 s baseline and the 10 s target, and not a quiet measurement.
  - `verify/mod.rs`: 38.3, 41.3 and 46.7 s (median 41.3).
  - `runner/mod.rs`: 49.1, 29.3 and 24.2 s (median 29.3).
  - greenlift-policy was never recompiled.
  - t18 now covers the post-t09 tree. Rollback line, as in t08: a quiet median above 21 s gets a follow-up, and the cut stays.
- Windows: the `cfg!(windows)` arms in `tooling.rs` put the Windows leg on this PR, and the merge waits for it.

Rode along, outside Phase 1's paths:
- the `.adr` pack refresh (worktree-task Start: `greentopo add --check` was behind);
- follow-ups f50-f60 (the boundary inbox filing).

## Implementation review
- implementation-review (opus): round 1 approve-with-changes, with the plan record (fixed here), plan-text mismatches (recorded above) and ride-along paths (explained); delta approve-with-changes; 13 candidates ruled fine.
- backend: round 1 approve-with-changes; finding 1 (MEMBERS unchecked) fixed in `3a865c459`; layout-fault short-circuit deliberate; delta approve.
- lang:rust: round 1 approve-with-changes, delta approve. Deliberate: I/O in `tooling` (the probe adapter, not pure) and the blanket `pub mod` (`publish = false`).
- unix: round 1 approve-with-changes (trailer text, recorded above), delta approve. architect: approve; carried by ancestry.
- Deliberate: no automated test for `check_members` (implementation-review delta, low). It has the same coverage as the gate's other layout checks, observed by planted mutations.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:python,lang:rust,po,tui,unix body-sha=a2365c7188b0 -->
