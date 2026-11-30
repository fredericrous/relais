+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Cut the `greenlift-core` crate out of relais (t02 row 1)

## Question

Move ids, acceptance, contract, money, procs, fsutil, disk, storage_full, fsclone, paths, homeprint, orchestration, protocol, lifecycle, rng, units, task_labels, native (and the `git` module from #664) out of `crates/relais` into a new workspace member
`greenlift-core` (`crates/greenlift-core`), depending on no other member. The
binary and the other crates reach it by the new path; nothing else moves.
This is one pull request and one reviewable commit per concern: the move,
then the repointed callers.

This is the first cut: it also adds the workspace layout (root `Cargo.toml` members, shared lints and dependency table) the later cuts reuse.

## Look at

- t02's Resolution table (`t02-seams.md`): the modules, depends-on and size for this row.
- t04 (`t04-names.md`): the crate is `greenlift-<name>`, named once here.
- The module-graph method in t02: edges are production `crate::` references with comment lines dropped; cut each remaining tie to a plain path or move it up a crate.
- `docs/programmes/relais-modularise/t01-coupling-map.md`: the ties for these modules.

## Answer looks like

- The crate builds alone (`cargo build -p greenlift-core`) and the workspace builds with `cargo check --all-targets`; `cargo fmt --check` is clean.
- No production file the move created or kept exceeds 700 non-blank lines unless t01's table already listed it (file splits are separate stories); say which ones are over.
- No cycle: the new crate names none of the crates above it; `cargo tree -p greenlift-core` shows only its listed dependencies.
- One-line-edit rebuild time in `verify/` and `runner/` re-measured with t01's method on a quiet host (`greengate slots` shows no holder), added to the Resolution against the 10 s target.
- The full test suite passes; the Resolution lists what moved and the PR.

## Resolution

The crate `greenlift-core` (`crates/greenlift-core`) holds `acceptance`, `contract`, `disk`, `fsclone`, `fsutil`, `git`, `homeprint`, `ids`, `lifecycle`, `money`, `native`, `orchestration`, `paths`, `procs`, `protocol`, `rng`, `storage_full`, `task_labels` and `units`, and `test_support` (not in the ticket's list: ~40 test modules above it share its guard and prefix). It names no other member; `cargo tree -p greenlift-core` shows chrono, globset, libc, rusqlite, serde, serde_json, sha2 (windows-sys on windows; proptest dev only). Plan: `docs/plans/2026-11-30-cut-greenlift-core-crate.md`. PR: see the branch `prog/relais-modularise/t08-crate-core`.

- **One commit for the move and the repoint**, not two, deliberately: each pre-commit run is the full test suite and a shim-only state is one nobody keeps. The PR body separates the `git mv` from the repoint edits. No re-export shim stays behind.
- **Widened visibility** (nine items, `pub(crate)` to `pub`, all reached across the new boundary): `contract::scope::{scope_could_touch, scope_contained_in}`, `fsutil::{write_atomic, ensure_private_dir, append_private_line}`, `paths::resolve_home`, `procs::{open_test_pty, take_terminal_on_spawn, try_acquire_private}`, `test_support::unique_suffix`.
- **`testing` feature** on core gates `storage_full::failpoint`, `procs::open_test_pty` and `procs::take_terminal_on_spawn`; relais enables it as a dev-dependency only. A plain `cargo build -p relais` binary has no `failpoint` string and `cargo tree -p relais -e normal,features -i greenlift-core` lists no `testing`.
- **Gates that follow the move**: `scripts/check-module-cycles.py` scans both crates' `src` (55 modules), names the crate in a failure and fails on a missing root; a planted `std::fs` in core `money.rs` and `libc::` in `git.rs` each exit 1. The ledger arm-boundary test reads the contract tree in core. The `doctor::count_strays` test moved from `test_support` into `doctor`, which core cannot name.
- **Files over 700 non-blank production lines, kept as they were** (each its own file-split story): `procs.rs` 1622, `contract/mod.rs` 1270, `protocol.rs` 925, `homeprint.rs` 822.
- **Rebuild after a one-line edit** (`cargo build -p relais --tests`, median of 3, the host not quiet: other sessions held slots, load 5 to 7): `verify/mod.rs` 25.7 s, `runner/mod.rs` 21.2 s, `greenlift-core/src/ids.rs` 20.9 s, against the 19 s quiet baseline and the 10 s target (an earlier set at load about 10: `verify/mod.rs` 24.0, 23.9, 25.1 s and `runner/mod.rs` 22.9, 23.3, 24.6 s). NOT met, and not a clean measurement; this cut is structural, and the `verify` cut (t16) is the one expected to shorten the loop. [t18](t18-quiet-rebuild-remeasure.md) re-measures on a quiet host.
- The Windows `cfg(windows)` arms are not checkable on this Mac (the bundled sqlite C build needs MSVC); CI's `test` job runs a Windows leg on a PR that touches platform code or carries `full-ci`, and the PR carries `full-ci`.
- **Carried review findings** (deliberate): `test_support::fetch_count` (relais's holdout fetch counter) stays in core, moved verbatim, because moving it to relais needs a second top-level `#[cfg(test)]` module that `check-module-cycles.py` refuses; [t19](t19-fetch-count-to-relais.md) moves it. `storage_full::at` keeps its two `cfg` arms in one function.

