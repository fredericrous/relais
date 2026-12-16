+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Cut the `greenlift-programme` crate out of relais (t02 row 8)

## Question

Move `programme` out of `crates/relais` into a new workspace member
`greenlift-programme` (`crates/greenlift-programme`), depending on
`greenlift-core` only. The binary reaches it by the new path; nothing else
moves. epic-vocabulary's t01 closed on 2026-12-16 with no rename, so the
crate takes the word "programme" and nothing waits any longer.

## Look at

- t02's Resolution table (`t02-seams.md`), row 8: the module, its size, and
  that it depends only on `procs`, `fsutil`, `paths` and `git_command`.
  Count its ties again: the module has grown since 2026-11-27.
- t04 (`t04-names.md`): the crate is `greenlift-<name>`, named once here.
- `docs/programmes/epic-vocabulary/t01-vocabulary.md`, Resolution: the word
  stays.
- t17 (`t17-crate-report.md`), Resolution: the shape of the last cut, and
  its recorded deviation (one commit for the move and the repoint).

## Answer looks like

- The crate builds alone (`cargo build -p greenlift-programme`) and the workspace builds with `cargo check --all-targets`; `cargo fmt --check` is clean.
- No cycle: the new crate names none of the crates above it; `cargo tree -p greenlift-programme` shows only its listed dependencies.
- No production file the move created or kept exceeds 700 non-blank lines unless it already did; say which ones are over, and file their splits (`programme/`, `cli/programme.rs`) as tickets.
- The `child-cycles-*` gates and the manifest gate scan the new crate.
- The full test suite passes; the Resolution lists what moved and the PR.

## Resolution

gist: `greenlift-programme` holds `programme` (32 files, 412 tests) on `greenlift-core` alone; relais reaches it with no shim, and the child-cycle gate waits on t37.

The crate `greenlift-programme` (`crates/greenlift-programme`) holds the `programme` module, moved unchanged, behind a `lib.rs` that lists it and a `version()`. Its one member dependency is `greenlift-core`; `cargo tree -p greenlift-programme --depth 1 -e normal` adds only chrono, clap, serde, serde_json, sha2 and toml, the same versions and features as relais (`testing` only on the dev graph). relais reaches it as `greenlift_programme::programme::<item>`. Plan: `docs/plans/2026-12-16-cut-greenlift-programme-crate.md`. PR: the branch `prog/relais-modularise/t33-crate-programme`.

- **One commit for the move and the repoint** (deviation, as t08 to t17 recorded): the move alone does not compile.
- **Ties recounted** (21,472 lines, 2026-12-16): inside the module, `crate::` names only `crate::programme`; outside it, `greenlift_core` (`procs`, `git`, `fsutil`, `paths`, `disk`, `test_support`) and the six third-party crates. One test-only path tie holds: `launch.rs` reads `../../claude-plugin/skills/programme/SKILL.md` from `CARGO_MANIFEST_DIR`, and the crate sits at the depth of `crates/relais`.
- **Widened:** one item, `programme::spawn_worker` (`pub(crate)` to `pub`); every other moved file is byte-identical to `origin/main`.
- **One tie kept on purpose:** `session_state::State` derives `clap::ValueEnum` (`relais native session-state --state`), so the crate depends on `clap`; [t38](t38-programme-session-state-clap.md) moves the derive to the CLI.
- **Gates:** `check-module-cycles.py` reads the crate (`MEMBERS`, which also parses every member manifest): 59 modules, no cycle. `child-cycles-cli` still covers `cli/programme` (`CYCLES: none`). **Deviation:** no `child-cycles-programme` gate is wired: the crate's children hold four cycles and a `use super::*;` the script refuses, a refactor beyond a move; [t37](t37-programme-children-cycles.md) breaks them and wires the gate.
- **Files over 700 non-blank production lines**, all moved or kept unchanged and all over on `origin/main` too: in the crate `load.rs` 1960, `herdr.rs` 1203, `budget.rs` 958, `drive.rs` 946, `parse.rs` 791, `claim/store.rs` 762, `graph.rs` 748, filed as [t35](t35-split-programme-crate-files.md); in relais `cli/programme/drive.rs` 2362, `cli/programme.rs` 2332, `cli/programme/launch.rs` 1063, `watch.rs` 886, `notify.rs` 884, `watch/roots.rs` 862, filed as [t36](t36-split-cli-programme-files.md).
- **Checks:** `cargo build -p greenlift-programme`, `cargo check`/`clippy --workspace --all-targets -D warnings` and `cargo fmt --check` exit 0. Tests: 412 `#[test]` in `programme` on `origin/main`, 412 listed (`cargo test -p greenlift-programme --lib -- --list`) and passed in the crate, 0 `programme::` left in the relais lib (`cargo test -p relais --lib -- --list`). The lists were compared by count, not line by line: the other 31 moved files are byte-identical to `origin/main` and `mod.rs` differs by one visibility word, so the test names are the same. `cargo test --workspace --no-fail-fast`: every target passes but `it`, 397 passed and 2 failed, `programme_cli::a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock` and `release_scenarios::bounded_change_end_to_end_with_receipt_status_explain_report_and_feedback` (the same two in an earlier full run); `cargo test -p relais --test it -- <those two names>` exits 0 (load flakes at host load 270, as f133 and t15 recorded). `Cargo.lock` gains only the new package and the relais dependency line; no `crate::programme`, `relais::programme` or `crates/relais/src/programme` path is left (`features/work-programme-tickets.md` repointed). CLI parity with `NO_COLOR=1 COLUMNS=80`, this branch's binary against one built from `origin/main` (698c515a3): `programme --help`, `programme --bogus`, `programme list --help`, `programme drive --help`, `programme graph --help` and `native session-state --session x --state bogus` give identical stdout, stderr and exit (0, 2, 0, 0, 0, 2; possible values `working, idle, waiting, ended`).
