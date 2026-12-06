---
status: done
branch: prog/relais-modularise/t17-crate-report
repos: [relais]
adrs: [ADR-0075, ADR-0076, ADR-0080]
ticket: relais:relais-modularise/t17-crate-report
plan-id: p-01M96D7X5TNNNQPJH0K12M1135
---
# Cut the greenlift-report crate

## Review panel
👉 **Decide:** none: approve if cutting `report` with `clap` kept as a deliberate dependency is acceptable.
📍 relais · 1 PR · next: commit, implementation review, land. Panel: backend, rust, architect, po, tui, unix (sonnet-5-5); codex: not run (programme drive).
**Changed by review:** verification gained test-count, Cargo.lock, stale-path and CLI-parity checks; clap recorded as a tie; one-commit override stated.
**Verdicts:** round 1: 5 approve-with-changes, 1 approve; round 2: 5 approve, 1 tui change applied then backend approve; 4 low carried; words 309 → 487 (×1.58, review-driven checks only); remove 0, merge 0.

## Picture
```
 relais (binary: runner, coordinator, cli, ...)
        |
        v
 greenlift-report      report
   |    |     |    |     |    \
   v    v     v    v     v     v
 core policy admission ledger routing verify    nothing flows back up
```

The picture shows the new crate sitting on the six below it, with the binary above.

## Goal
`relais-modularise` t17 (t02 row 7): move `report` out of `crates/relais` into a
new workspace member `crates/greenlift-report`, on top of crates 1-6. relais
reaches it as `greenlift_report::report::<item>`.

## Upward ties
None: `report` already names only `greenlift_*` crates and `super`. One new
dependency, `clap`, because `report::Dimension` derives `clap::ValueEnum` (the
`--by` value of `relais report`); no other third-party crate is new to the workspace. It uses the same `clap` version and features as relais, a deliberate tie (a CLI-parsing dependency in a domain crate). Follow-up: with a second consumer, move the derive to a mirror enum in `cli/report.rs` and drop `clap` here.

## Non-goals
- No behaviour change, no file split, no rename, no shim.
- `report/mod.rs` (4909 non-blank lines with its inline tests) and `report/harness.rs` (801; it moves with the module) stay over 700: listed in t01, split in later stories.

## Code review
- relais: backend, lang:rust (unix, tui, architect left out: strings and calls move as they were, no new edge)

## Changes
1. `git mv crates/relais/src/report crates/greenlift-report/src/report`, add `Cargo.toml` and `lib.rs`, add the member and the `relais` dependency, drop `pub mod report;` from relais, repoint callers (`crate::report`, `relais::report` to `greenlift_report::report`).
2. Gate: `MEMBERS` of `scripts/check-module-cycles.py` gains the crate.
3. One commit for the move and the repoint, as t08 to t16 recorded (t16 is the precedent). This overrides the ticket's "move, then repointed callers" wording on purpose: the move alone does not compile.

## Verification
- `cargo build -p greenlift-report`, `cargo check --workspace --all-targets`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`: exit 0.
- `cargo test --workspace`: exit 0.
- Module-cycle script: exit 0.
- `cargo test --workspace` counts: the `report::` tests listed by `cargo test -p greenlift-report -- --list` equal the count in relais on `origin/main`; `git diff Cargo.lock` shows only the new member, no new external package.
- `grep -rn 'crate::report\|relais::report' crates` finds nothing stale.
- CLI parity: build `origin/main` in a scratch worktree and run both binaries with `NO_COLOR=1 COLUMNS=80`, output piped (not a TTY). `relais report --help`, `relais report --by nonsense` (exit 2) and `relais report --by` (no value, exit 2) give byte-identical stdout, stderr and exit code (`diff` of the captures), including the possible-values list for `--by`.
- `cargo tree -p greenlift-report --depth 1`: core, policy, admission, ledger, routing, verify and third-party crates only, no `relais`.
- Rebuild after a one-line edit in `verify/` and in `runner/`, t01's method, with `greengate slots` showing no holder, against the 10 s target (over 10 s is recorded, not a blocker; t18 re-measures; slower than t16's number is said in the Resolution).

## Full reviews (reference)
Round 1 (sonnet): backend, rust, architect, po, tui approve-with-changes; unix approve. Shared asks: observable parity checks, clap tie, test count. po's `harness.rs` finding rejected: it lives in `report/` and moves. Round 2: all approve. Carried into implementation: backend's `crate::` grep over the new crate and the clearer wording of relais's dependency; unix's capture method and `[workspace.dependencies]` clap (the workspace has no such table; features are compared by `cargo tree -e features`).

## Observed
- `cargo check --workspace --all-targets`, `cargo fmt --all --check`: exit 0. `cargo clippy --workspace --all-targets -- -D warnings`: exit 0 (`clippy=0`).
- Module-cycle script: 54 modules, no cycle. `cargo tree -p greenlift-report --depth 1 -e normal`: chrono, clap, serde, serde_json and the six member crates; no `relais`.
- `cargo test -p greenlift-report`: 84 passed; `report::` tests on `origin/main`: 84. `git diff --text Cargo.lock`: only the new member and its entry under relais.
- `grep 'crate::' crates/greenlift-report/src`, and for `crate::report` / `relais::report` under `crates`: no hit.
- CLI parity (NO_COLOR=1 COLUMNS=80, piped): `report --help` exit 0, `--by nonsense` exit 2, `--by` exit 2; stdout, stderr and exit code identical between this branch's binary and the primary checkout's pre-cut binary (built 2026-12-03).
- Workspace tests: see the pushed PR's checks and the pre-push gate (the local queue held them for hours).
- Rebuild after a one-line edit in `verify/` and `runner/`: not measured (no quiet host); t18 re-measures.

## Implementation review
- implementation-review: round 1 approve-with-changes (parity unrun, no Observed, comment accuracy: fixed); delta approve-with-changes, the same two items fixed here.
- backend: approve-with-changes, low (parity, holds-until wording): fixed or carried; delta approve. lang:rust: approve, low carried (clap tie, `version()`).

<!-- panel: repos=relais adds=contract reviewers=backend,lang:rust,architect,po,tui,unix body-sha=d64274c05952 -->
