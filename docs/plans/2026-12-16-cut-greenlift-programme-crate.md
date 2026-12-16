---
status: active
branch: prog/relais-modularise/t33-crate-programme
repos: [relais]
adrs: [ADR-0075, ADR-0076, ADR-0080]
ticket: relais:relais-modularise/t33-crate-programme
plan-id: p-01M9ZJHJK5H0A6SFNZ3YYTX33Q
---
# Cut the greenlift-programme crate

## Review panel
👉 **Decide:** none: approve if cutting `programme` with `clap` kept as a recorded tie is acceptable.
📍 relais · 1 PR · next: commit, implementation review, land. Panel: backend, rust, architect, po, tui, unix (sonnet-5-5); codex: not run (programme drive).
**Changed by review:** test-list equality and SKILL.md path tie; repo-wide stale grep and parity of stdout, stderr and exit; clap and rollback lines.
**Verdicts:** round 1: 6 approve-with-changes; round 2: backend approve-with-changes, 5 low or medium carried; words 379 → 513 (×1.35, review-driven checks only); remove 0, merge 0.

## Picture
```
 relais (binary: runner, coordinator, cli, ...)
        |
        v
 greenlift-programme    programme
        |
        v
 greenlift-core         nothing flows back up
```

The picture shows the new crate sitting on `greenlift-core` alone, with the binary above.

## Goal
`relais-modularise` t33 (t02 row 8): move `programme` out of `crates/relais` into a new workspace member `crates/greenlift-programme`, depending on `greenlift-core` only. relais reaches it as `greenlift_programme::programme::<item>`. The word "programme" stays (epic-vocabulary t01).

## Upward ties
Recounted on 2026-12-16 on the 21,472-line module: `grep 'crate::'` over `programme` finds only `crate::programme` paths; outside the module it names `greenlift_core` (`procs`, `git`, `fsutil`, `paths`, `disk`, `test_support`) and third-party `serde`, `serde_json`, `toml`, `chrono`, `sha2` and `clap` (one `ValueEnum` derive in `session_state`). So the crate depends on `greenlift-core` plus those six crates, same versions and features as relais; nothing is new to the workspace. One test-only tie remains: `launch.rs` reads `../../claude-plugin/skills/programme/SKILL.md` from `CARGO_MANIFEST_DIR`; it holds because the crate sits at the same depth as `crates/relais`.

## Non-goals
- No behaviour change, no file split, no rename, no shim.
- Production files over 700 non-blank lines move as they are; the splits are filed as tickets (`programme/`, `cli/programme.rs`).
- `clap` (one `ValueEnum` derive in `session_state`) stays a dependency for now; a ticket is filed to move it to the CLI layer.
- The child-cycle gate does not scan `programme/` yet: its children hold four cycles (`budget`/`orchestrator`, `host`/`watch`/`session_state`, `watch::resume`/`watch::roots`), a refactor, so a ticket is filed instead.

## Code review
- relais: backend, lang:rust

## Changes
1. `git mv crates/relais/src/programme crates/greenlift-programme/src/programme`, add `Cargo.toml` and `lib.rs`, add the member and the `relais` dependency, drop `pub mod programme;` from relais, repoint callers (`crate::programme`, `relais::programme` to `greenlift_programme::programme`), widen what the binary uses and was `pub(crate)`.
2. Gate: `MEMBERS` of `scripts/check-module-cycles.py` gains the crate (it also parses every member manifest).
3. One commit for the move and the repoint, as t08 to t17 recorded: the move alone does not compile. Rollback is a `git revert` of that commit.

## Verification
- `cargo build -p greenlift-programme`, `cargo check --workspace --all-targets`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`: exit 0.
- `cargo test --workspace`: exit 0; the `programme::` test list (`cargo test -p greenlift-programme -- --list`, the lines ending `: test`) equals the `programme::` list in relais on `origin/main`, and relais runs none after the move; `the_skill_keeps_the_ticket_protocol_heading` passes.
- `python3 scripts/check-module-cycles.py`: exit 0.
- `cargo tree -p greenlift-programme --depth 1 -e normal`: `greenlift-core` and third-party crates only, with no `testing` feature on the normal graph.
- `grep -rn 'crate::programme\|relais::programme\|crates/relais/src/programme'` over the repository (not `target/`, `.git/`, `docs/`) finds nothing stale; `git diff Cargo.lock` shows the new package entry plus the relais dependency line.
- `grep -rn 'CARGO_MANIFEST_DIR\|include_str!\|CARGO_BIN_EXE\|type_name' crates/greenlift-programme` lists the path-dependent spots; each resolves inside the crate.
- `relais programme --help`, `relais programme --bogus` and an invalid enum value: stdout, stderr and exit status compared separately, with `NO_COLOR=1 COLUMNS=80`, between this branch's binary and `origin/main`'s, identical.
- Items widened from `pub(crate)` to `pub` are listed and counted in the Resolution.
- Files over 700 non-blank production lines are counted and named in the Resolution.

## Full reviews (reference)
Round 1 (sonnet): all six approve-with-changes; shared asks were a command for the test-list check, the SKILL.md path tie, parity beyond `--help`, and a bound on widened items. po's before/after rebuild timings rejected: t18 re-measures. Round 2 backend carried into implementation: the Code review profile reasons (security and ops left out: no behaviour change, no new dependency, no deploy file), a `cargo test -p relais -- --list | grep -c '^programme::'` expecting 0, the Resolution kept in the ticket file, lockfile and gate edit riding in the one commit, and naming the invalid enum value in the parity check.

<!-- panel: repos=relais adds=contract reviewers=backend,lang:rust,architect,po,tui,unix body-sha=3b26599c936d -->
