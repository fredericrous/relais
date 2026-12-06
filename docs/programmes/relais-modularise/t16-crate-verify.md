+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t15-crate-routing"]
repos = ["relais"]
+++
# Cut the `greenlift-verify` crate out of relais (t02 row 6)

## Question

Move verify, repo, exhaustion out of `crates/relais` into a new workspace member
`greenlift-verify` (`crates/greenlift-verify`), depending on crates 1-5. The
binary and the other crates reach it by the new path; nothing else moves.
This is one pull request and one reviewable commit per concern: the move,
then the repointed callers.

## Look at

- t02's Resolution table (`t02-seams.md`): the modules, depends-on and size for this row.
- t04 (`t04-names.md`): the crate is `greenlift-<name>`, named once here.
- The module-graph method in t02: edges are production `crate::` references with comment lines dropped; cut each remaining tie to a plain path or move it up a crate.
- `docs/programmes/relais-modularise/t01-coupling-map.md`: the ties for these modules.

## Answer looks like

- The crate builds alone (`cargo build -p greenlift-verify`) and the workspace builds with `cargo check --all-targets`; `cargo fmt --check` is clean.
- No production file the move created or kept exceeds 700 non-blank lines unless t01's table already listed it (file splits are separate stories); say which ones are over.
- No cycle: the new crate names none of the crates above it; `cargo tree -p greenlift-verify` shows only its listed dependencies.
- One-line-edit rebuild time in `verify/` and `runner/` re-measured with t01's method on a quiet host (`greengate slots` shows no holder), added to the Resolution against the 10 s target.
- The full test suite passes; the Resolution lists what moved and the PR.

## Resolution

gist: `greenlift-verify` holds verify, repo and exhaustion on top of core, policy, admission, ledger and routing; relais reaches it with no shim, and a one-line edit rebuilds in about 9-10 s.

The crate `greenlift-verify` (`crates/greenlift-verify`) holds `verify` (with `heavy`, `junit`, `stamps`, `end`, `follow`, `holdout_run`), `repo` (with `detect`) and `exhaustion`, behind a `lib.rs` that lists them and a `version()`. `cargo tree -p greenlift-verify --depth 1` shows core, policy, admission, ledger, routing, chrono, globset, greenharness-slots, quick-xml, serde, serde_json and toml, and no `relais`. relais reaches it as `greenlift_verify::<module>::<item>`. Plan: `docs/plans/2026-12-06-cut-greenlift-verify-crate.md`. PR: the branch `prog/relais-modularise/t16-crate-verify`.

- **One commit for the move and the repoint** (deviation, as t08 to t15 recorded).
- **One upward tie cut.** `verify::baseline_key` took `context::ToolVersions` and only serialised it: it takes `&impl Serialize`. A relais test (`tool_versions_key_a_baseline_as_their_json_object_does`) pins that a real `ToolVersions` keys as its four-field JSON object does, so stored baselines are not retired. The `compile_fail` doctest in `verify/end.rs` now names `greenlift_verify::verify::CheckEnd`. The junit fixtures moved with the code to `crates/greenlift-verify/tests/fixtures/junit`.
- **No item widened to `pub`**: nothing relais called was crate-private.
- **Gate:** `check-module-cycles.py` reads the crate (`MEMBERS`): no cycle.
- **Files over 700 non-blank production lines**, all listed in t01 and unchanged: `verify/mod.rs` (3451), `verify/heavy.rs` (1761); `verify/heavy/tests.rs` (3232) is test-only.
- **Rebuild after a one-line edit** (`cargo build -p relais --tests`, comment appended, `greengate slots` showing 0 of 3 held, load about 5): `verify/mod.rs` 9.8 s then 9.8 s, `runner/mod.rs` 9.0 s. All at or under the 10 s target, on a host that was quiet by the slot measure but not idle; t18 re-measures on a truly quiet host.
- **Checks:** `cargo check --workspace --all-targets` exit 0; `cargo test -p greenlift-verify --doc` 1 passed (the `end.rs` `compile_fail`); the key test `tool_versions_key_a_baseline_as_their_json_object_does` passed; the commit gate's `cargo-test`, clippy and fmt checks passed on the cut commit (32 checks; the suite ran inside it). `greenspotter-size` reports the moved functions' lengths as a warning only, as on main.
- **Dependencies:** `quick-xml` and `globset` left relais's manifest with their last caller.
- **Not done:** a live before/after capture of a `relais verify` run; the moved files differ from main only in the `baseline_key` signature and the repointed paths. A literal key captured from `origin/main` was not pinned.
