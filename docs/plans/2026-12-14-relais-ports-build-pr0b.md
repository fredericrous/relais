---
status: done
branch: prog/arch-dep-checks/t14-relais-ports-build
repos: [relais]
adrs: [ADR-0056, ADR-0054]
ticket: decisions:arch-dep-checks/t14-relais-ports-build
plan-id: p-01M9SFDXK6JYP9247W5A9BKS2K
---
# Relais ports build, PR 0b contract

## Review panel

👉 **Decide:** none — approve if PR 0b may break the 4 cycles on main before the contract lands.
📍 relais · 2 phases done · next: PR 1. Panel: backend, lang:rust, platform, tui, unix (sonnet-5-5); codex: not installed.
**Changed by review:** the cycle cuts named (`host.rs` leaf, `Held` into `load`); one CI install step; exact version check first in `make lint`.
**Verdicts:** round 1: 5 approve-with-changes; round 2: 5 approve; implementation delta (TS cycles found): 4 approve, 2 approve-with-changes, then backend approve; deferral delta: backend approve, 4 resolved; 14 carried; words 807 → 1423 (×1.76, fixes and measured facts exempt); remove 0, merge 0.
📄 Full reviews: [2026-12-14-relais-ports-build-pr0b.reviews.md](2026-12-14-relais-ports-build-pr0b.reviews.md)

## Picture

```
 greenspotter.toml: no [architecture]   CI lint job and make lint
   holds-until plugin hooks acyclic      greenspotter 0.22.1, ast-grep
                                         0.51.0 (sha256), lint-tools,
                                         greenspotter check .
 4 Rust cycles on main broken (report, hook, programme x2)
 check-child-cycles.py stays until PR 8
```

The picture shows the cycles broken, the pinned tools and the check that will carry the contract once it lands.

## Goal

PR 0b of the eleven relais PRs in the decided ports rewrite (decisions `docs/plans/2026-12-13-relais-ports-rewrite.md`). It records the spike, breaks the 4 Rust cycles on main (the prerequisite for the contract), pins greenspotter and ast-grep in CI and `make lint-tools`, and makes CI and `make lint` run `greenspotter check .`. The `[architecture]` contract is deferred until `claude-plugin/hooks` is acyclic (Decision log); until then `check-child-cycles.py` also guards `report`. PR 1 onward follows.

## Spike record (go: reshape)

Measured with greenspotter 0.22.1 (adr-lint was renamed greenspotter; the version CI will pin) on relais `a99eafac3`, in a scratch worktree:

- Clean tree, no contract: `greenspotter check crates` exit 0, no findings, 3 s; `greenspotter check .` takes 3.1 s with no contract and 15.5 s with one (it skips gitignored paths).
- The cycle check reads every language: on `claude-plugin/hooks` (TypeScript) it finds 35 cycle edges in 12 files around `store.ts`, a hub whose type imports close the loop with `runs`, `transcript`, `map`, `pane` and `ui`. A path argument does not confine it: a staged rename or deletion of a source file widens `check`, the commit gate's included, to the whole tree.
- Partial contract (`only_in` rusqlite and libc, cycles on): exit 1, 11 `components.acyclic-dependencies` findings in 4 groups, all outside the script's 8 directories, so `make lint` misses them today (Rust only; the TypeScript ones above come on top): `report::build` ↔ `report::by_model`; `hook::respond` ↔ `hook::resume`; `programme::{frontier, load, pause}`; `programme::session_state` ↔ `programme::watch` (and `watch::roots`).
- Planted cycles, one two-child cycle in each of the script's 8 directories (`greenlift-ledger/src`, `runner`, `cli`, `coordinator`, `admission/admission`, `verify/verify`, `policy/src`, `doctor`): a finding in each. A cycle through the parent `pub use` re-exports of `doctor` (`hooks` ↔ `local_state` through `crate::doctor::{count_strays, plugin_finding}`): a finding. `use rusqlite::…` in `runner/config.rs` and `use libc` in `admission/gate.rs`: one `boundaries.own-the-interface` finding each.
- Layers: a Rust `modules` layer places modules of any package (`crate::runner` application, `crate::coordinator` delivery); a planted `runner → crate::coordinator::client` import is an `architecture.dependency-rule` finding. An import of another workspace crate (`greenlift_ledger::…` from `runner`, about 200 lines) is never a layer finding: layers do not span packages. `only_in` on a workspace crate name does work: `imports = ["greenlift_ledger"]`, allowed in the delivery paths, flags 54 files (runner 71 lines, `greenlift-routing` 64, `greenlift-report` 44, `shared_state` 19, `adapter` 10, `resume.rs`, `native_pricing.rs`).
- Verdict: **reshape**, the plan's stated fallback. Crate order stays enforced by Cargo; PR 8 writes module layers per package plus `only_in` entries on the workspace crates (`greenlift_ledger` first). The ports do not change, so PR 1 may start.
- Inputs for PR 8, recorded now: `runner/evidence.rs:40` imports `crate::coordinator::process_alive` (application → delivery, no PR owns it yet); `greenlift-ledger/src/test_support.rs:5` `use super::*` is flagged once it sits in a layer; `shared_state`, `adapter`, `resume.rs` and `native_pricing.rs` name `greenlift_ledger` and are outside the plan's file set; `resume`, `native_pricing` and `quiet` are in no layer of the decided table; top-level module names `admission`, `router`, `trust` and `test_support` exist in two crates each, so a `crate::X` layer entry matches both: PR 8 places those by `paths` globs, which place files of any crate.

## Non-goals

- No layers, no `greenlift_ledger` `only_in`: PR 8 (they fail until the ports land).
- `scripts/check-child-cycles.py` and its call sites stay until PR 8, which proves the glob case.
- No behaviour change: the cycle fixes move items between sibling modules.

## Code review

- relais: backend, lang:rust, platform (unix and tui left out: no command-line or output change; architect left out: the design was reviewed in t13)

## Behaviour

- The four cycles are broken by moving items, with no logic change, in one commit per cycle (bisectable):
  - `report`: `accepted_by_person` moves from `build.rs` to `by_model.rs` (`build` already imports `by_model`);
  - `hook`: `Coverage`, `Gathered`, `Skip`, `SkipReason`, `GATHER_ERROR_MAX` and `GATHER_THREAD_NAME` move from `respond.rs` to a new leaf `hook/gather.rs` (declared in `hook/mod.rs`); `respond.rs` and `resume.rs` import them from it, no re-export is needed, since nothing outside `hook` names them;
  - `programme` (frontier, load, pause): `has_handoff` moves from `frontier.rs` to `load.rs` with its fence test, keeping `pub`; the method `Programme::paused` (the one `load → pause` edge, a call to `pause::held`) moves into an `impl Programme` block in `pause.rs`, so `Held` stays in `pause` and `read_at_origin` stays `pub(super)` in `load.rs`;
  - `programme` (session_state, watch): `watch/host.rs` moves to a sibling leaf `programme/host.rs` and takes `is_uuid`, `Argv` and `RegistryAnswer` from `watch.rs` with it; `watch` re-exports all of them as today (`cli/programme/watch.rs` names `watch::RegistryAnswer`); `session_state` imports `super::host`, so `watch` and `watch/roots.rs` depend on `session_state` one way only.
- `greenspotter.toml` gains no `[architecture]` yet: a comment with `holds-until: 2027-03-31` says the contract (`only_in` `rusqlite` in `crates/greenlift-ledger/**` and `crates/greenlift-core/src/storage_full*`; `only_in` `libc`, `windows_sys` in `crates/greenlift-core/src/procs*`; cycles on) lands once `claude-plugin/hooks` is acyclic. Its 35 TypeScript cycle edges would fail the cycle check, which reads every language, and `general.no-disabled-safety` rules out waiving them or writing `cycles.check = false`.
- CI `lint` job: one install step fetches greenspotter 0.22.1 (`greenharness/greenspotter`) and ast-grep 0.51.0 (`ast-grep/ast-grep`, its required version) with `gh release download` (the API path the 2026-11-08 comment requires), each into its own new directory under `$RUNNER_TEMP`, checks each with `sha256sum -c -` before unpacking, extracts only the `ast-grep` member of the zip with `unzip -j` (so `sg`, `newgrp` on Linux, never reaches PATH), appends both directories to `$GITHUB_PATH` and prints both `--version`s. Then `greenspotter sync --check` (moved off 0.20.0) and `greenspotter check .` run as later steps, bare: exit 1 (findings) and 3 (could not run) both fail the job.
- `make lint-tools`, a prerequisite of `lint` (so it runs before `cargo fmt`), checks both binaries: `command -v`, then the whole `--version` line compared with `=` to `greenspotter 0.22.1` and `ast-grep 0.51.0` (so `0.22.10` is refused). It tests both before reporting, prints `lint: <tool> <found version|not found>, <version> required (install: <command>)` on stderr for each, and exits 1. CI runs `make lint-tools` after its install step, so a pin bumped in one file and not the other fails CI. `greenspotter check .` runs bare after `cargo check`, before the Python cycle scripts. Each install hint is the release page URL, pasteable on any host.
- Until the contract lands, `check-child-cycles.py` also runs on `crates/greenlift-report/src/report` in the Makefile and `ci.yaml` (clean at HEAD, flagged at the merge base); PR 8 removes it with the script. `hook` and `programme` stay unguarded until the contract: the script reads doc-comment paths as edges (`decide.rs` names `respond`) and refuses the test glob in `programme/owner_record.rs`, changes beyond this PR.
- `features/admit-agents-under-limits.md` lists the new `hook/gather.rs`, which the implementation review found unmapped.
- The comments that say a contributor need not install greenspotter for `make lint` (`ci.yaml`, `Makefile`) are rewritten to say it now needs both binaries.
- `greengate.conf` already blocks `pre-commit-greenspotter-check` on staged files; with no contract it checks the exact code rules only, as today. Rollback is a revert of the PR; no data is written.

## Verification

- After each cycle commit: `cargo test -p relais -p greenlift-report` passes, including the moved `has_handoff` fence test.
- `greenspotter check .` on the branch: exit 0, no findings; `greenspotter layers summary` prints nothing.
- `greenspotter sync --check` with 0.22.1 on the branch: exit 0.
- TypeScript, in a scratch worktree with the contract: a new two-file cycle in `claude-plugin/hooks` gives one finding per new edge; main has exactly 35 TypeScript cycle findings (the evidence for the deferral).
- `git diff origin/main -- claude-plugin` is empty.
- The planted proof above, rerun on the branch head with the contract in a scratch worktree: one finding per planted cycle; `only_in` planted for `rusqlite` (in `runner`), `libc` and `windows_sys` (outside `procs*`), each flagged.
- `make lint` green; with greenspotter missing from `PATH`, or a fake greenspotter or ast-grep printing a wrong version (`0.22.10`, `0.50.0`), it fails on stderr naming the tool, exit non-zero, in under a second.
- The test count of the moved code equals the merge base's (`#[test]` in `programme/`, `hook/`, `greenlift-report`); `cargo test --workspace` runs at the push gate.
- CI's `lint` job green on the PR.

## Phases

- [x] Phase 1 — cycles broken: `crates/greenlift-report/src/report/build.rs`, `crates/greenlift-report/src/report/by_model.rs`, `crates/relais/src/hook/respond.rs`, `crates/relais/src/hook/resume.rs`, `crates/relais/src/hook/gather.rs`, `crates/relais/src/hook/mod.rs`, `crates/relais/src/programme/frontier.rs`, `crates/relais/src/programme/load.rs`, `crates/relais/src/programme/pause.rs`, `crates/relais/src/programme/session_state.rs`, `crates/relais/src/programme/watch.rs`, `crates/relais/src/programme/watch/roots.rs`, `crates/relais/src/programme/watch/host.rs`, `crates/relais/src/programme/host.rs`, `crates/relais/src/programme/mod.rs`, `crates/relais/src/cli/programme/watch.rs`
- [x] Phase 2 — gates, contract deferred: `greenspotter.toml`, `.github/workflows/ci.yaml`, `Makefile`, `features/admit-agents-under-limits.md`

## Verification record

- `greenspotter check .` on the branch head (no contract): exit 0, no findings, 3.1 s; `layers summary` prints nothing (0 bytes), so the SessionStart architecture rule (t05) shows no contract. With the contract, 15.5 s and exit 0 only with the waivers the implementation review refused; on main, 11 Rust and 35 TypeScript cycle findings.
- After the cycle commits: `cargo check -p relais -p greenlift-report --all-targets` clean; `cargo clippy -p relais -p greenlift-report --all-targets -- -D warnings` clean; `cargo test -p greenlift-report` 91 passed; `cargo test -p relais --lib -- programme:: hook::` 461 passed, including the moved `programme::load::tests::a_handoff_heading_inside_a_fence_is_not_one` and `a_held_pause_keeps_a_programme_out_of_ready_until_its_day`. `cargo test --workspace` runs at the push gate (`cargo-test-linux`), not locally: the host was at load 40 to 90 with 10 to 14 jobs queued.
- `greenspotter sync --check` with 0.22.1: exit 0.
- Planted proof on the branch head with the contract applied in a scratch worktree (the branch carries none): a finding in each of the 8 directories, for the `doctor` re-export cycle, and `boundaries.own-the-interface` for `rusqlite` in `runner/config.rs`, `libc` in `admission/gate.rs` and `windows_sys` in `admission/decision.rs`. TypeScript: a new two-file cycle in `claude-plugin/hooks` gives one finding per new edge; on main with the contract, exactly 35 findings, exit 1.
- `git diff origin/main -- claude-plugin`: empty (the waivers were reverted after the implementation review).
- `make lint-tools`: with greenspotter and ast-grep missing from `PATH`, or fakes printing `greenspotter 0.22.10` and `ast-grep 0.50.0`, it prints one `lint: …` line per tool, each with an install command, on stderr and fails in about 1 s; with the real binaries, exit 0. The full `make lint` was not run locally (host load 40 to 90); CI's `lint` job is its record.
- Test count of the moved code: 552 `#[test]` at the merge base `a99eafac3` and at HEAD (main has 553 since: #1003 added one in `report/mod.rs`).
- CI's `install greenspotter and ast-grep` step: the 0.22.1 tarball holds `greenspotter-0.22.1-x86_64-unknown-linux-gnu/greenspotter` and its sha256 matches; the ast-grep zip holds `ast-grep` and `sg`, sha256 measured from the 0.51.0 release asset.

## Decision log

- 2026-12-14 — `Programme::paused` moves to `pause.rs` instead of `Held` moving to `load.rs`: `load` also called `pause::held`, so the reviewed cut left the cycle.
- 2026-12-14 — the `[architecture]` contract is deferred, not landed with waivers: the cycle check reads TypeScript too, `claude-plugin/hooks` has 35 real cycle edges (type-only imports count, ADR-0054), and the implementation review ruled their waivers out under `general.no-disabled-safety` (a suppression needs a cause outside the repository). `cycles.check = false` would turn a rule off in configuration, the same rule. Untangling the plugin hooks is a value-import refactor of its render path (`pane` → `transcript` → `ui` → `pane`), outside this PR. It is filed as a follow-up (its id is assigned when the drive files it) and blocks the contract and PR 8; PR 1 may start, since its gate is the spike verdict.
- 2026-12-14 — the cycles broken in `hook` and `programme` stay unguarded until the contract, a window the deferral accepts; `report` is guarded by the script meanwhile.
- 2026-12-14 — CI and `make lint` check `.`, not `crates`, so they see what the commit gate sees (a staged rename widens it to the whole tree).

## Implementation review

- implementation-review (opus): approve-with-changes, then Delta approve-with-changes; waivers reverted, `holds-until` added, record filled; 2 lows deliberate: the Verification wording stands (body bound after round 2), the `lint-tools` message names the tool in its required string.
- backend (sonnet): approve-with-changes, then Delta approve; release-page URLs, pin check in CI, feature file; 2 lows need no edit.
- lang:rust (sonnet): approve-with-changes, then Delta approve; lows fixed.
- platform (sonnet): approve-with-changes, then Delta approve; pins checked by `make lint-tools`; low deliberate: the `holds-until` date lives once, in `greenspotter.toml`.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,platform,tui,unix body-sha=583cd0cb95ed -->
