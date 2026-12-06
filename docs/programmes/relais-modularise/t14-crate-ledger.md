+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t13-crate-admission"]
repos = ["relais"]
+++
# Cut the `greenlift-ledger` crate out of relais (t02 row 4)

## Question

Move ledger out of `crates/relais` into a new workspace member
`greenlift-ledger` (`crates/greenlift-ledger`), depending on `greenlift-core`, `greenlift-policy` and `greenlift-admission`. The
binary and the other crates reach it by the new path; nothing else moves.
This is one pull request and one reviewable commit per concern: the move,
then the repointed callers.

## Look at

- t02's Resolution table (`t02-seams.md`): the modules, depends-on and size for this row.
- t04 (`t04-names.md`): the crate is `greenlift-<name>`, named once here.
- The module-graph method in t02: edges are production `crate::` references with comment lines dropped; cut each remaining tie to a plain path or move it up a crate.
- `docs/programmes/relais-modularise/t01-coupling-map.md`: the ties for these modules.

## Answer looks like

- The crate builds alone (`cargo build -p greenlift-ledger`) and the workspace builds with `cargo check --all-targets`; `cargo fmt --check` is clean.
- No production file the move created or kept exceeds 700 non-blank lines unless t01's table already listed it (file splits are separate stories); say which ones are over.
- No cycle: the new crate names none of the crates above it; `cargo tree -p greenlift-ledger` shows only its listed dependencies.
- One-line-edit rebuild time in `verify/` and `runner/` re-measured with t01's method on a quiet host (`greengate slots` shows no holder), added to the Resolution against the 10 s target.
- The full test suite passes; the Resolution lists what moved and the PR.

## Resolution

gist: `greenlift-ledger` holds the whole ledger on top of core, policy and admission; relais reaches it with no shim.

The crate `greenlift-ledger` (`crates/greenlift-ledger`) holds the `ledger` module: its `mod.rs` is the crate's `lib.rs`, the 24 children sit beside it, and `RoutedBy` joins them. Member dependencies are `greenlift-core`, `greenlift-policy` and `greenlift-admission`; `cargo tree -p greenlift-ledger --depth 1 -e normal` adds only chrono, rusqlite, serde and serde_json. relais reaches it as `greenlift_ledger::<item>`. Plan: `docs/plans/2026-12-06-cut-greenlift-ledger-crate.md`. PR: the branch `prog/relais-modularise/t14-crate-ledger`.

- **One commit for the move and the repoint** (deviation, as t08, t09 and t13 recorded).
- **Two upward ties cut.**
  - `route::RoutedBy` moved down into the ledger crate (`routed_by.rs`, round-trip test with it); `route` and every caller import it from `greenlift_ledger`, no re-export is left in `route`.
  - `verify::Receipt`: the ledger read only `policy_hash`, so it now deserialises a one-field struct. Difference: a stored receipt that has a policy hash but would not parse as a full `Receipt` no longer reads as corrupt there. Pinned by `runs::tests::task_policy_hash_reads_only_the_policy_hash_field` (extra fields read, `{}` is corrupt, no receipt is `None`).
- **Widened for relais's use:** `router` module and `RankZeroOutcome`; `failpoint` and four test helpers (`check_timing_phases`, `check_timing_carries`, `attempt_endings`, `verification_snapshot_saved_at`) now sit under `cfg(any(test, feature = "testing"))`. The `testing` feature (`default = []`) is enabled only from relais's `[dev-dependencies]`; `cargo tree -p relais -e normal,features -i greenlift-ledger` shows no `testing`.
- **Arm-boundary test** now reads the CLI tree in relais, the contract tree in core and the ledger tree in its own crate.
- **Gates:** `MEMBERS` gains the crate; a flat-module member (`FLAT_MEMBERS`) is not keyed by module name, since its `admission` and `router` would merge with other members' (module gate: 54 modules, no cycle); `check-child-cycles` now points at `crates/greenlift-ledger/src` in the Makefile, `greengate.conf` and `ci.yaml`.
- **Files over 700 non-blank production lines**, all already over on `origin/main`: `router.rs`, `runs.rs`, `transitions.rs`, `usage.rs`, `trials.rs`, `lib.rs`, `successor.rs`; none grew.
- **Child-cycle gate** reads the crate's `src` with `lib.rs` as the facade and `crate::X` as an item of it, so `runs` again lists `evidence` and `error`.
- **Tests:** `cargo test --workspace` passes, 0 failed (ledger crate 170 passed). Moved tests that ran include `routed_by_round_trips_through_its_string_form` and `nothing_a_model_can_reach_names_a_trials_arm`. clippy `-D warnings` and fmt are clean.
- **Rebuild after a one-line edit: not measured.** The host was queued behind other sessions' jobs for the whole ticket (load above 14, no quiet window). [t18](t18-quiet-rebuild-remeasure.md) re-measures the post-cut tree on a quiet host against the 10 s target.

