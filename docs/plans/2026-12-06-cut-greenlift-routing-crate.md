---
status: done
branch: prog/relais-modularise/t15-crate-routing
repos: [relais]
adrs: [ADR-0075, ADR-0076, ADR-0080]
ticket: relais:relais-modularise/t15-crate-routing
plan-id: p-01M960WX83WY6WVGVS97YZ7YM9
---
# Cut the greenlift-routing crate

## Review panel
👉 **Decide:** none: approve if cutting the crate with test doubles for the three upward test ties is acceptable.
📍 relais · 1 PR · next: commit, implementation review, land. Panel: backend, rust, architect, po, tui, unix (all sonnet-5-5); codex: not run (programme drive).
**Changed by review:** verification states expected results and the 10 s outcome; writers `#[doc(hidden)]` with a caller grep; version test and test names added.
**Verdicts:** round 1: 5 approve-with-changes, 1 approve; round 2: 4 approve-with-changes, 2 approve; backend delta approve-with-changes; 9 carried; words 337 → 530 (×1.57, review-driven verification and safeguards only); remove 0, merge 0.

## Picture
```
 relais (binary: verify, runner, report, coordinator, cli, ...)
        |
        v
 greenlift-routing     route, router, learn, trust, review_outcome
   |    |     |    \
   v    v     v     v
 core policy admission ledger     nothing flows back up
```

The picture shows the new crate sitting on the four below it, with the binary above.

## Goal
`relais-modularise` t15 (t02 row 5): move `route`, `router`, `learn`, `trust`
and `review_outcome` out of `crates/relais` into a new workspace member
`crates/greenlift-routing`, depending on core, policy, admission and ledger.
relais reaches it as `greenlift_routing::<module>::<item>`.

## Upward ties, cut
- `router::repo_context` called `repo::locate_repo_root` (`repo` stays above):
  it moves to relais's `cli/native.rs`, and `router_state` takes the context
  as an argument.
- `learn` stamps `crate::version()`: the new crate has its own `version()`
  (the workspace version via `version.workspace = true` and `CARGO_PKG_VERSION`; a test in relais asserts it equals `relais::version()`).
- Tests that reached up: the learning-cycle tests used `shared_state`'s node
  pointers, one `learn::dataset` test used `runner::live_trial` and
  `verify::Receipt`, and one `learn::typed_gate` test the live settle path.
  The cycle tests run against a small `PointerWrites` double (`TestPointers` mirrors `NodePointers`: the node half and a shared pointer that moved first; the real one is pinned by `shared_state::fake::tests::a_shared_pointer_ahead_is_healed_before_the_next_swap` and `a_shared_pointer_naming_an_artifact_this_node_lacks_fails_closed`), and the other two settle the trial row directly with the
  outcome `runner::live_trial` gives it (`runner::live_trial::tests::a_budget_stop_settles_by_its_cause_under_the_new_rule_and_errored_under_the_old` pins that mapping).

## Non-goals
- The anonymous `(PathBuf, Option<RepoPolicy>)` context of `router_state` becomes a named type if a second caller appears.
- No behaviour change, no file split, no rename, no shim. The on-disk formats and paths of the router, learn and trust files are unchanged.

## Code review
- relais: backend, lang:rust, architect (unix, tui left out: no command-line output changes)

## Changes
1. `git mv` the five modules; `lib.rs` lists them; repoint callers
   (`crate::` / `relais::` to `greenlift_routing`).
2. Widen to `pub` only the writers relais's shared state reaches (its `local.rs` and `fake.rs` are the only callers): `trust::grant`, `grant_repository`, `add_grant_to`, the `write_*` of `router` and `learn::envelope`. Each already takes its lock and sets its file mode inside the function; each gets `#[doc(hidden)]` and a doc note saying it is internal to relais's shared state (a stopgap until the writers sit behind the `shared_state` seam); a grep finds no caller outside `crates/relais/src/shared_state/`.
3. Gates: `MEMBERS` gains the crate.
4. One commit for the move and the repoint, as t08, t09, t13 and t14 recorded.

## Verification
- `cargo build -p greenlift-routing`, `cargo check --workspace --all-targets`, `cargo fmt --check`, clippy `-D warnings`: exit 0.
- `cargo test --workspace`: exit 0, every moved module's tests still run.
- The module-cycle script: exit 0, no cycle.
- `cargo tree -p greenlift-routing`: core, policy, admission, ledger and third-party crates only, no `relais`.
- A count of non-blank production lines of every moved file: none grew, files over 700 are named in the Resolution.
- The one-line-edit rebuild in `verify/` and `runner/` by t01's method when `greengate slots` shows no holder; the before and after times go in the Resolution against the 10 s target (the outcome: a one-line edit in `verify/` or `runner/` rebuilds in 10 s or less). A result over 10 s does not block this merge, because the cut is a precondition; the Resolution says so. When no quiet window comes, t18 re-measures.
- The existing router, learn and trust tests (paths, modes, round trips) pass unmodified and the diff touches no fixture; the moved writers are unchanged lines; the `println!`/`eprintln!` sites of the five modules are the same set.
- `greenlift_routing::version()` equals `relais::version()` (a relais test).

## Full reviews (reference)
Round 1 (sonnet): backend, rust, architect, po approve-with-changes (about 15k tokens, 12 s each); tui approve-with-changes; unix approve. Findings: verification lacked expected results (applied); the `PointerWrites` double is a mirror (tests named); writers widened to `pub` (listed, hidden, doc notes); version equality test (added); rebuild re-measure required (applied).
Round 2: backend, rust, po, architect approve-with-changes; tui, unix approve. High: po wanted the rebuild outcome stated (applied). Carried into implementation: round-trip byte test of on-disk files, outside-crate mode test, `Review panel` wording, test-count before/after, a gate that only `shared_state` references the writers, the named-type follow-up for the router context.
Backend delta on the final body: approve-with-changes, medium and low only (carried): name the file holding `MEMBERS`, add the caller grep and test count as observed Verification entries.

## Observed
- `cargo build`/`check --workspace --all-targets`, fmt, clippy `-D warnings`: exit 0. Module-cycle script: 54 modules, no cycle. `cargo tree -p greenlift-routing`: core, policy, admission, ledger, chrono, rusqlite, serde, serde_json, sha2, toml, toml_edit; no `relais`.
- `cargo test --workspace`: the first run had one load flake (`programme_cli::a_ctrl_c_during_the_fetch`, passes alone); the commit gate for 96eb1fd19 then ran the whole suite green (31 checks passed). routing 520, ledger 170.
- Caller grep: only `shared_state/local.rs` and `fake.rs`. `println!`/`eprintln!` sites: same set less `repo_context`'s, which moved. Not run: the byte round-trip of on-disk files, the before-cut test count, the rebuild times (host never quiet; t18).

## Implementation review
- implementation-review: round 1 approve-with-changes (manifest comments, stopgap end condition, recorded checks: fixed); delta approve-with-changes, only the Resolution's test line (the gate run is recorded here instead).
- backend: approve-with-changes, fixed; delta approve. lang:rust: approve-with-changes (low), delta approve. architect: approve-with-changes, delta approve.

<!-- panel: repos=relais adds=contract reviewers=backend,lang:rust,architect,po,tui,unix body-sha=b71812bc1093 -->