+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t08-crate-core"]
repos = ["relais"]
+++
# Cut the `greenlift-policy` crate out of relais (t02 row 2)

## Question

Move policy, catalog, outcome, tooling, backend out of `crates/relais` into a new workspace member
`greenlift-policy` (`crates/greenlift-policy`), depending on `greenlift-core`. The
binary and the other crates reach it by the new path; nothing else moves.
This is one pull request and one reviewable commit per concern: the move,
then the repointed callers.

## Look at

- t02's Resolution table (`t02-seams.md`): the modules, depends-on and size for this row.
- t04 (`t04-names.md`): the crate is `greenlift-<name>`, named once here.
- The module-graph method in t02: edges are production `crate::` references with comment lines dropped; cut each remaining tie to a plain path or move it up a crate.
- `docs/programmes/relais-modularise/t01-coupling-map.md`: the ties for these modules.

## Answer looks like

- The crate builds alone (`cargo build -p greenlift-policy`) and the workspace builds with `cargo check --all-targets`; `cargo fmt --check` is clean.
- No production file the move created or kept exceeds 700 non-blank lines unless t01's table already listed it (file splits are separate stories); say which ones are over.
- No cycle: the new crate names none of the crates above it; `cargo tree -p greenlift-policy` shows only its listed dependencies.
- One-line-edit rebuild time in `verify/` and `runner/` re-measured with t01's method on a quiet host (`greengate slots` shows no holder), added to the Resolution against the 10 s target.
- The full test suite passes; the Resolution lists what moved and the PR.

## Resolution

The crate `greenlift-policy` (`crates/greenlift-policy`) holds `policy` (with `budgets` and `recipe`), `catalog`, `outcome`, `tooling` and `backend`, and the `claude --help` fixtures `catalog` parses. Its only member dependency is `greenlift-core`. `cargo tree -p greenlift-policy --depth 1 -e normal` shows chrono, greenlift-core, serde, serde_json, toml and toml_edit. Its one dev-dependency is greenlift-core with `testing`, and `cargo test -p greenlift-policy` passes when run alone (151 tests). relais reaches the modules as `greenlift_policy::<module>` with no shim. Plan: `docs/plans/2026-11-30-cut-greenlift-policy-crate.md`. PR: see the branch `prog/relais-modularise/t09-crate-policy`.

- **One commit for the move and the repoint**, not two, as in t08 (a deviation, recorded in the plan). Every move in the commit is a pure rename (100%), except `policy/mod.rs`, which lost the two moved tests, and the visibility lines of `budgets.rs` and `tooling.rs`.
- **Four items widened** from `pub(crate)` to `pub`, the exact set `cargo check` forced:
  - `policy::TOPO_KEY`: the greentopo integration key, which `context` and the runner preflight read;
  - `policy::Bound`, through its `budgets` re-export: the budget bound kind that `verify/heavy.rs` reports;
  - `tooling::default_bin`: the default program for an integration, used by `context`, `verify`, `runner` and `doctor`;
  - `tooling::exists_in_any_form`: the PATH probe `context` uses to find greentopo.

  These are the policy layer's own probe and budget vocabulary. No `testing` feature was needed.
- **The two upward test ties**, `the_heavy_lease_fields_are_additive_and_unwritten_when_unset` and `a_request_without_a_disk_ask_is_written_without_one_and_an_old_one_parses`, moved whole into `admission`'s tests under their names. Only their `CommandSpec` and `MachineSettings` paths were qualified. Nothing was split or deleted.
- **The module gate**: `scripts/check-module-cycles.py` scans three roots, with the same 55 modules as before the cut. Its feature check now parses every member manifest with `tomllib`, covering inline, table and `[target.*.dependencies]` forms. Each failing mutation exited 1 with its message on stderr and empty stdout, and no traceback:
  - `std::fs` in `outcome.rs`;
  - `std::env` in `recipe.rs`;
  - inline, table and target `features` on greenlift-policy's normal entry;
  - an unparsable manifest;
  - a renamed root.

  The dev-dependency form exits 0.
- **Files over 700 non-blank production lines**: `policy/mod.rs` 2787, which t01 lists. It is unchanged, and so is every other moved file.
- **Rustdoc**: 5 unresolved links before and after.
- **Tests**: `cargo test` at the workspace root: 3355 passed, 0 failed and 5 ignored over 11 suites, the same as `origin/main` (whose code tree is t08's tested tip); greenlift-policy alone: 151 passed.
- **Rebuild after a one-line edit** (`cargo build -p relais --tests`, 3 samples): `verify/mod.rs` 38.3, 41.3 and 46.7 s; `runner/mod.rs` 49.1, 29.3 and 24.2 s. The host was saturated (3 of 3 slots held, load 11 to 13), so this is not a quiet measurement: NOT met against the 19 s baseline and the 10 s target. greenlift-policy was never recompiled after those edits, the observable this cut controls. [t18](t18-quiet-rebuild-remeasure.md) now re-measures the post-t09 tree on a quiet host.
- The Windows `cfg!(windows)` arms in `tooling.rs` make `ci-platform-touched.sh` classify the PR as platform code, so its Windows leg runs and the merge waits for it.
