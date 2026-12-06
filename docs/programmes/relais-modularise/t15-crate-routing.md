+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t14-crate-ledger"]
repos = ["relais"]
+++
# Cut the `greenlift-routing` crate out of relais (t02 row 5)

## Question

Move route, router, learn, trust, review_outcome out of `crates/relais` into a new workspace member
`greenlift-routing` (`crates/greenlift-routing`), depending on crates 1-4. The
binary and the other crates reach it by the new path; nothing else moves.
This is one pull request and one reviewable commit per concern: the move,
then the repointed callers.

## Look at

- t02's Resolution table (`t02-seams.md`): the modules, depends-on and size for this row.
- t04 (`t04-names.md`): the crate is `greenlift-<name>`, named once here.
- The module-graph method in t02: edges are production `crate::` references with comment lines dropped; cut each remaining tie to a plain path or move it up a crate.
- `docs/programmes/relais-modularise/t01-coupling-map.md`: the ties for these modules.

## Answer looks like

- The crate builds alone (`cargo build -p greenlift-routing`) and the workspace builds with `cargo check --all-targets`; `cargo fmt --check` is clean.
- No production file the move created or kept exceeds 700 non-blank lines unless t01's table already listed it (file splits are separate stories); say which ones are over.
- No cycle: the new crate names none of the crates above it; `cargo tree -p greenlift-routing` shows only its listed dependencies.
- One-line-edit rebuild time in `verify/` and `runner/` re-measured with t01's method on a quiet host (`greengate slots` shows no holder), added to the Resolution against the 10 s target.
- The full test suite passes; the Resolution lists what moved and the PR.

## Resolution

gist: `greenlift-routing` holds route, router, learn, trust and review_outcome on top of core, policy, admission and ledger; relais reaches it with no shim.

The crate `greenlift-routing` (`crates/greenlift-routing`) holds the five modules, each with its children, behind a `lib.rs` that lists them and a `version()`. Member dependencies are `greenlift-core`, `greenlift-policy`, `greenlift-admission` and `greenlift-ledger`; `cargo tree -p greenlift-routing --depth 1 -e normal` adds only chrono, rusqlite, serde, serde_json, sha2, toml and toml_edit. relais reaches it as `greenlift_routing::<module>::<item>`. Plan: `docs/plans/2026-12-06-cut-greenlift-routing-crate.md`. PR: the branch `prog/relais-modularise/t15-crate-routing`.

- **One commit for the move and the repoint** (deviation, as t08, t09, t13 and t14 recorded).
- **Upward ties cut.**
  - `router::repo_context` called `repo::locate_repo_root` (`repo` stays above): it moved to `cli/native.rs` and `router_state` takes `(PathBuf, Option<RepoPolicy>)` as an argument. The warning text is unchanged.
  - `learn` stamped `crate::version()`: the new crate has its own `version()` from the workspace version; `the_routing_crate_stamps_the_version_relais_reports` pins equality.
  - Three groups of tests reached up. The learning-cycle tests used `shared_state`'s node pointers; they now run against `TestPointers`, a mirror of `NodePointers` (the real one is pinned by `shared_state::fake::tests::a_shared_pointer_ahead_is_healed_before_the_next_swap` and `a_shared_pointer_naming_an_artifact_this_node_lacks_fails_closed`). A `learn::dataset` test and a `learn::typed_gate` test used `runner::live_trial` and `verify::Receipt`; they now settle the trial row directly with the outcome `live_trial` gives it (pinned by `runner::live_trial::tests::a_budget_stop_settles_by_its_cause_under_the_new_rule_and_errored_under_the_old`). Known gap: nothing ties `TestPointers` to `NodePointers` beyond those named tests.
- **Widened to `pub`** (for relais's `shared_state`, the only callers, `#[doc(hidden)]` with a doc note): `trust::grant`, `grant_repository`, `add_grant_to`, `router::write_envelope`, `write_envelope_if_absent`, `write_off`, `learn::envelope::write_auto_promote`, `write_auto_promote_if_absent`, `write_off`.
- **Gate:** `check-module-cycles.py` reads the crate (`MEMBERS`): 54 modules, no cycle. No child-cycle gate was added for `learn`, `route` or `router`.
- **Files over 700 non-blank production lines**, all over on `origin/main` too: `learn/comparison.rs` (1154), `learn/cycle.rs` (1128), `learn/dataset.rs` (921), `learn/evaluate.rs` (1216), `review_outcome.rs` (768), `route/candidate.rs` (1206), `route/mod.rs` (1016), `router/wire.rs` (743), `trust.rs` (713; grew 9 lines of doc notes). Only `trust.rs` grew.
- **Tests:** `cargo test --workspace` on the final tree: relais lib 1675 passed; the `it` target 387 passed and 1 failed, `programme_cli::a_ctrl_c_during_the_fetch`, which passes alone (load flake, host load above 14); every other target passes (greenlift-routing 520, ledger 170, core, policy, admission, and the relais `programme_*`, `install_watcher` and `shared_state_cli` targets). Clippy `-D warnings` and fmt are clean.
- **Rebuild after a one-line edit in `verify/` and `runner/`: not measured.** The host was queued behind other sessions' jobs for the whole ticket (no quiet window), so there is no number against the 10 s target; [t18](t18-quiet-rebuild-remeasure.md) re-measures the post-cut tree on a quiet host. The result does not gate this merge.
- **Checks and what they showed.** Callers of the widened writers: `grep` finds only `shared_state/local.rs` and `shared_state/fake.rs`. `println!`/`eprintln!` sites of the five modules: the same set before and after, less the one `eprintln!` of `repo_context`, which moved with it to `cli/native.rs` unchanged. The on-disk files and their tests are untouched (no fixture in the diff); the byte round-trip of the router, learn and trust files was not run. The test count before the cut was not taken.
- **Review fixes.** `router_state` is handed the repository context only after the machine settings read well (a bad `machine.toml` prints no `relais.toml` warning first, as before); the dependency manifest carries a line per dependency; the writers carry a `holds-until` line.
- **Follow-ups:** the anonymous router-state context tuple becomes a named type if a second caller appears.
