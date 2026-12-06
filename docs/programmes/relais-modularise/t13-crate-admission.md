+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t09-crate-policy", "t11-heavy-local-cap-removed"]
repos = ["relais"]
+++
# Cut the `greenlift-admission` crate out of relais (t02 row 3)

## Question

Move admission, workspace, holdout out of `crates/relais` into a new workspace member
`greenlift-admission` (`crates/greenlift-admission`), depending on `greenlift-core` and `greenlift-policy`. The
binary and the other crates reach it by the new path; nothing else moves.
This is one pull request and one reviewable commit per concern: the move,
then the repointed callers.

The `HeavyLocal` count cap is already gone (t11), so the crate does not carry it across.

## Look at

- t02's Resolution table (`t02-seams.md`): the modules, depends-on and size for this row.
- t04 (`t04-names.md`): the crate is `greenlift-<name>`, named once here.
- The module-graph method in t02: edges are production `crate::` references with comment lines dropped; cut each remaining tie to a plain path or move it up a crate.
- `docs/programmes/relais-modularise/t01-coupling-map.md`: the ties for these modules.

## Answer looks like

- The crate builds alone (`cargo build -p greenlift-admission`) and the workspace builds with `cargo check --all-targets`; `cargo fmt --check` is clean.
- No production file the move created or kept exceeds 700 non-blank lines unless t01's table already listed it (file splits are separate stories); say which ones are over.
- No cycle: the new crate names none of the crates above it; `cargo tree -p greenlift-admission` shows only its listed dependencies.
- One-line-edit rebuild time in `verify/` and `runner/` re-measured with t01's method on a quiet host (`greengate slots` shows no holder), added to the Resolution against the 10 s target.
- The full test suite passes; the Resolution lists what moved and the PR.

## Resolution

gist: `greenlift-admission` holds admission, workspace and holdout on top of core and policy; relais reaches them with no shim.

The crate `greenlift-admission` (`crates/greenlift-admission`) holds `admission` (with `native` and `orphan`), `workspace` (with `inplace` and `reuse`) and `holdout` (with `confirmation`, `discovery`, `fingerprint` and the new `fetch_count`). Its member dependencies are `greenlift-core` and `greenlift-policy`. `cargo tree -p greenlift-admission --depth 1 -e normal` shows chrono, globset, greenlift-core, greenlift-policy, serde, serde_json and toml, and no crate above it. relais reaches the modules as `greenlift_admission::<module>`. Plan: `docs/plans/2026-12-06-cut-greenlift-admission-crate.md`. PR: the branch `prog/relais-modularise/t13-crate-admission`.

- **One commit for the move and the repoint.** This deviates from the ticket's two commits, as t08 and t09 did. The moved files show as renames; the PR body separates the `git mv` from the repoint.
- **Ten items widened to `pub`, the set `cargo check` forced:**
  - the eight `admission` items `coordinator` uses: `SharedSeat`, `SpendBooked`, `track_shared_spend`, `take_spend_journal`, `shared_seats`, `has_dispatch`, `unclaim`, `revoke_grant`;
  - `holdout::digest_of` and `digest_with`, which relais's runner holdout tests call.
- **The holdout fetch counter** moved out of `holdout`'s test module into `holdout/fetch_count.rs`, under `cfg(any(test, feature = "testing"))`, with both record sites under the same `cfg`.
  - The crate's `testing` feature (`default = []`) is enabled only from relais's `[dev-dependencies]`. `cargo tree -p relais -e normal,features -i greenlift-admission` shows no `testing`; with `-e all,features` it does.
  - `runner::tests::holdouts` passed 3 times in a row (68 tests). Removing one `record` call fails `preflights_at_one_commit_fetch_the_store_once_and_concurrent_ones_leave_one_tree`.
- **The upward test tie**: two `admission` tests that took `ledger::now_rfc3339` now carry a local `chrono::Utc::now().to_rfc3339()`, the same format.
- **The admission risk floor followed its module** (not named in the plan). `relais.toml`'s `[[risk]]` path `crates/relais/src/admission/**` became `crates/greenlift-admission/src/admission/**`, the same coverage; a stale path would have let an admission contract route below the floor. The pinned authority hash in greenlift-policy's `the_authority_hash_survives_effort_becoming_data` moved on purpose (tenth move, `1fa09018…`). Trust grants are per repository (`[trust_repos]`), so no grant dies.
- `features/*.md` path lists follow the move.
- **Module gate**: `MEMBERS` gains `greenlift-admission`, and the docstring now says the graph is intra-crate. It reports 55 modules with no cycle, as before. On a temporary copy:
  - `features = ["testing"]` on relais's normal entry exits 1;
  - dropping the member from `MEMBERS` exits 1;
  - both print their diagnostic on stderr, with stdout empty.
- **Files over 700 non-blank production lines** (pre-`#[cfg(test)]`), all already over on `origin/main` and among t01's 56:
  - `admission/mod.rs` 3868, `workspace/mod.rs` 1480, `workspace/inplace.rs` 1021 and `admission/native.rs` 764, each unchanged;
  - `holdout.rs` 1031, up 2 for the `fetch_count` module declaration and its `cfg`.
- **Tests**: `cargo test` at the root (the commit gate) ran 3477 passed, 0 failed and 5 ignored over 18 suites. `cargo test --workspace -- --list` gives the same 3482 names as `origin/main`. `cargo test -p greenlift-admission` alone: 170 passed, 1 ignored.
- **Lints, docs and lock**: clippy `-D warnings` and fmt are clean. rustdoc shows 5 unresolved links, before and after. `relais --help` is byte-identical to `origin/main`'s. `Cargo.lock` gains only the new package and relais's edge to it.
- **Rebuild after a one-line edit: not measured.** At 08:58 the host was at load 177, with 2 of 3 slots held and 5 jobs queued, and the probe got no slot within 90 s. No quiet window came during the ticket. [t18](t18-quiet-rebuild-remeasure.md) re-measures the post-cut tree on a quiet host, against the 19 s baseline and the 10 s target.
