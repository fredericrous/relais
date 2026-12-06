+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t16-crate-verify"]
repos = ["relais"]
+++
# Cut the `greenlift-report` crate out of relais (t02 row 7)

## Question

Move report out of `crates/relais` into a new workspace member
`greenlift-report` (`crates/greenlift-report`), depending on crates 1-6. The
binary and the other crates reach it by the new path; nothing else moves.
This is one pull request and one reviewable commit per concern: the move,
then the repointed callers.

## Look at

- t02's Resolution table (`t02-seams.md`): the modules, depends-on and size for this row.
- t04 (`t04-names.md`): the crate is `greenlift-<name>`, named once here.
- The module-graph method in t02: edges are production `crate::` references with comment lines dropped; cut each remaining tie to a plain path or move it up a crate.
- `docs/programmes/relais-modularise/t01-coupling-map.md`: the ties for these modules.

## Answer looks like

- The crate builds alone (`cargo build -p greenlift-report`) and the workspace builds with `cargo check --all-targets`; `cargo fmt --check` is clean.
- No production file the move created or kept exceeds 700 non-blank lines unless t01's table already listed it (file splits are separate stories); say which ones are over.
- No cycle: the new crate names none of the crates above it; `cargo tree -p greenlift-report` shows only its listed dependencies.
- One-line-edit rebuild time in `verify/` and `runner/` re-measured with t01's method on a quiet host (`greengate slots` shows no holder), added to the Resolution against the 10 s target.
- The full test suite passes; the Resolution lists what moved and the PR.

## Resolution

gist: `greenlift-report` holds `report` (with its seven children) on top of core, policy, admission, ledger, routing and verify; relais reaches it with no shim.

The crate `greenlift-report` (`crates/greenlift-report`) holds the `report` module behind a `lib.rs` that lists it and a `version()`. Member dependencies are `greenlift-core`, `greenlift-policy`, `greenlift-admission`, `greenlift-ledger`, `greenlift-routing` and `greenlift-verify`; `cargo tree -p greenlift-report --depth 1 -e normal` adds only chrono, clap, serde and serde_json. relais reaches it as `greenlift_report::report::<item>`. Plan: `docs/plans/2026-12-06-cut-greenlift-report-crate.md`. PR: the branch `prog/relais-modularise/t17-crate-report`.

- **One commit for the move and the repoint** (deviation, as t08 to t16 recorded): the move alone does not compile.
- **No upward ties.** `report` already named only `greenlift_*` crates and `super`; the only lines added to the moved files are three `holds-until:` comments on `mod.rs` (the size gate sees a moved file as new). `grep 'crate::' crates/greenlift-report/src` finds nothing.
- **One tie kept on purpose:** `report::Dimension` derives `clap::ValueEnum` (the `--by` value of `relais report`), so the crate depends on `clap`, same version and features as relais. Follow-up: with a second consumer, move the derive to a mirror enum in `cli/report.rs` and drop `clap` here.
- **Gate:** `check-module-cycles.py` reads the crate (`MEMBERS`): 54 modules, no cycle.
- **Files over 700 non-blank production lines**, all over on `origin/main` too: `report/mod.rs` (4909 with its inline tests) and `report/harness.rs` (801). Neither grew.
- **Checks:** the `report::` test count is 84 on `origin/main` and 84 in the crate; `Cargo.lock` gains only the new member; no `crate::report` or `relais::report` path is left. CLI parity: `relais report --help`, `--by nonsense` and `--by` (no value) give byte-identical stdout, stderr and exit code (0, 2, 2) from this branch's binary and from the primary checkout's pre-cut debug binary (built 2026-12-03; `report` and `cli/report.rs` had no change since but the repoints), with `NO_COLOR=1 COLUMNS=80`; the possible-values list reads `task-class, tier, model, policy, repository, recipe, effort, task-type` in both.
- **Rebuild after a one-line edit in `verify/` and `runner/`: not measured** (the host queue held every build for hours); [t18](t18-quiet-rebuild-remeasure.md) re-measures the post-cut tree on a quiet host. The result does not gate this merge.
