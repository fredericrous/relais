---
status: active
branch: prog/arch-dep-checks/t14-relais-ports-build
repos: [relais]
adrs: [ADR-0056, ADR-0054]
ticket: decisions:arch-dep-checks/t14-relais-ports-build
plan-id: p-01M9SFDXK6JYP9247W5A9BKS2K
---
# Relais ports build, PR 0b contract

## Review panel

👉 **Decide:** none — approve if PR 0b may break the 4 cycles on main before the contract lands.
📍 relais · 2 phases · next: Phase 1. Panel: backend, lang:rust, lang:typescript, platform, tui, unix (sonnet-5-5); codex: not installed.
**Changed by review:** the cycle cuts named (`host.rs` leaf, `Held` into `load`); one CI install step; exact version check first in `make lint`.
**Verdicts:** round 1: 5 approve-with-changes; round 2: 5 approve; implementation delta (TS cycles found): 4 approve, 2 approve-with-changes, then backend approve; 14 carried; words 807 → 1423 (×1.76, fixes and measured facts exempt); remove 0, merge 0.
📄 Full reviews: [2026-12-14-relais-ports-build-pr0b.reviews.md](2026-12-14-relais-ports-build-pr0b.reviews.md)

## Picture

```
 greenspotter.toml [architecture]     CI lint job and make lint
   only_in rusqlite: ledger, storage    greenspotter 0.22.1, ast-grep
   only_in libc: core procs             0.51.0 (sha256 pinned)
   cycles on                            greenspotter check .
 first: 4 cycles on main broken (report, hook, programme x2)
 claude-plugin/hooks: 35 TypeScript edges waived
 check-child-cycles.py stays until PR 8
```

The picture shows the partial contract, the gate that runs it, and the cycles broken before it.

## Goal

PR 0b of the eleven relais PRs in the decided ports rewrite (decisions `docs/plans/2026-12-13-relais-ports-rewrite.md`). It records the spike, adds a partial `[architecture]` contract, and makes CI and `make lint` run `greenspotter check` on every crate. PR 1 onward follows.

## Spike record (go: reshape)

Measured with greenspotter 0.22.1 (adr-lint was renamed greenspotter; the version CI will pin) on relais `a99eafac3`, in a scratch worktree:

- Clean tree, no contract: `greenspotter check crates` exit 0, no findings, 3 s; `greenspotter check .` with the contract and the waivers, 15.5 s (it skips gitignored paths).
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

- relais: backend, lang:rust, platform (unix and tui left out: no command-line or output change; architect left out: the design was reviewed in t13; lang:typescript left out: the TypeScript change is comment lines only)

## Behaviour

- The four cycles are broken by moving items, with no logic change, in one commit per cycle (bisectable), before the contract commit:
  - `report`: `accepted_by_person` moves from `build.rs` to `by_model.rs` (`build` already imports `by_model`);
  - `hook`: `Coverage`, `Gathered`, `Skip`, `SkipReason`, `GATHER_ERROR_MAX` and `GATHER_THREAD_NAME` move from `respond.rs` to a new leaf `hook/gather.rs` (declared in `hook/mod.rs`); `respond.rs` and `resume.rs` import them from it, and `respond` re-exports what outside callers name;
  - `programme` (frontier, load, pause): `has_handoff` moves from `frontier.rs` to `load.rs` with its fence test, keeping `pub`; the method `Programme::paused` (the one `load → pause` edge, a call to `pause::held`) moves into an `impl Programme` block in `pause.rs`, so `Held` stays in `pause` and `read_at_origin` stays `pub(super)` in `load.rs`;
  - `programme` (session_state, watch): `watch/host.rs` moves to a sibling leaf `programme/host.rs` and takes `is_uuid`, `Argv` and `RegistryAnswer` from `watch.rs` with it; `watch` re-exports all of them as today (`cli/programme/watch.rs` names `watch::RegistryAnswer`); `session_state` imports `super::host`, so `watch` and `watch/roots.rs` depend on `session_state` one way only.
- `greenspotter.toml` gains `[architecture]`: `only_in` `rusqlite` in `crates/greenlift-ledger/**` and `crates/greenlift-core/src/storage_full*`; `only_in` `libc`, `windows_sys` in `crates/greenlift-core/src/procs*`; `[architecture.cycles] check = true`.
- CI `lint` job: one install step fetches greenspotter 0.22.1 (`greenharness/greenspotter`) and ast-grep 0.51.0 (`ast-grep/ast-grep`, its required version) with `gh release download` (the API path the 2026-11-08 comment requires), each into its own new directory under `$RUNNER_TEMP`, checks each with `sha256sum -c -` before unpacking, extracts only the `ast-grep` member of the zip with `unzip -j` (so `sg`, `newgrp` on Linux, never reaches PATH), appends both directories to `$GITHUB_PATH` and prints both `--version`s. Then `greenspotter sync --check` (moved off 0.20.0) and `greenspotter check .` run as later steps, bare: exit 1 (findings) and 3 (could not run) both fail the job.
- `make lint`'s first recipe line, before `cargo fmt`, checks both binaries: `command -v`, then the whole `--version` line compared with `=` to `greenspotter 0.22.1` and `ast-grep 0.51.0` (so `0.22.10` is refused). It tests both before reporting, prints `lint: <tool> <found version|not found>, <version> required (install: <release>)` on stderr for each, and exits 1. `greenspotter check .` runs bare after `cargo check`, before the Python cycle scripts.
- The 35 TypeScript cycle edges in `claude-plugin/hooks` each carry `// greenspotter: allow components.acyclic-dependencies -- <reason>` on the line above the import (comments only; untangling the hub is an inbox follow-up), so the whole tree checks clean and the commit gate refuses only a new cycle.
- The comments that say a contributor need not install greenspotter for `make lint` (`ci.yaml`, `Makefile`) are rewritten to say it now needs both binaries.
- `greengate.conf` already blocks `pre-commit-greenspotter-check` on staged files: from this PR on, a staged file in a new cycle is refused at commit. Rollback is a revert of the PR; no data is written.

## Verification

- After each cycle commit: `cargo test -p relais -p greenlift-report` passes, including the moved `has_handoff` fence test.
- `greenspotter check .` on the branch: exit 0, no findings (main: exit 1, 11 Rust and 35 TypeScript findings).
- `greenspotter sync --check` with 0.22.1 on the branch: exit 0.
- TypeScript, in a scratch worktree: a new unwaived two-file cycle in `claude-plugin/hooks` gives one finding per new edge and nothing else; with the 35 waivers stripped, `greenspotter check .` exits 1 with exactly 35 TypeScript findings.
- `git diff origin/main -- claude-plugin` adds only lines matching `^\+\s*// greenspotter: allow ` (35, in 12 files), and the plugin's tests (`make plugin`) pass.
- The planted proof above, rerun on the branch head in a scratch worktree: one finding per planted cycle; `only_in` planted for `rusqlite` (in `runner`), `libc` and `windows_sys` (outside `procs*`), each flagged.
- `make lint` green; with greenspotter missing from `PATH`, or a fake greenspotter or ast-grep printing a wrong version (`0.22.10`, `0.50.0`), it fails on stderr naming the tool, exit non-zero, in under a second.
- `cargo test --workspace`: the same test count as `main`, wall time within 10% of `main`'s.
- CI's `lint` job green on the PR.

## Phases

- [x] Phase 1 — cycles broken: `crates/greenlift-report/src/report/build.rs`, `crates/greenlift-report/src/report/by_model.rs`, `crates/relais/src/hook/respond.rs`, `crates/relais/src/hook/resume.rs`, `crates/relais/src/hook/gather.rs`, `crates/relais/src/hook/mod.rs`, `crates/relais/src/programme/frontier.rs`, `crates/relais/src/programme/load.rs`, `crates/relais/src/programme/pause.rs`, `crates/relais/src/programme/session_state.rs`, `crates/relais/src/programme/watch.rs`, `crates/relais/src/programme/watch/roots.rs`, `crates/relais/src/programme/watch/host.rs`, `crates/relais/src/programme/host.rs`, `crates/relais/src/programme/mod.rs`, `crates/relais/src/cli/programme/watch.rs`
- [x] Phase 2 — contract and gates: `greenspotter.toml`, `.github/workflows/ci.yaml`, `Makefile`, `claude-plugin/hooks/agents.ts`, `claude-plugin/hooks/callbacks.ts`, `claude-plugin/hooks/consent.ts`, `claude-plugin/hooks/events.ts`, `claude-plugin/hooks/map.ts`, `claude-plugin/hooks/pane.ts`, `claude-plugin/hooks/quiet-watch.ts`, `claude-plugin/hooks/routing.ts`, `claude-plugin/hooks/runs.ts`, `claude-plugin/hooks/store.ts`, `claude-plugin/hooks/transcript.ts`, `claude-plugin/hooks/ui.ts`

## Verification record

- `greenspotter check .` on the branch head: exit 0, no findings, 15.5 s; on main with the contract: 11 Rust and 35 TypeScript findings.
- After the cycle commits: `cargo check -p relais -p greenlift-report --all-targets` clean; `cargo clippy -p relais -p greenlift-report --all-targets -- -D warnings` clean; `cargo test -p greenlift-report` 91 passed; `cargo test -p relais --lib -- programme:: hook::` 461 passed, including the moved `programme::load::tests::a_handoff_heading_inside_a_fence_is_not_one` and `a_held_pause_keeps_a_programme_out_of_ready_until_its_day`. `cargo test --workspace` runs at the push gate (`cargo-test-linux`), not locally: the host was at load 40 to 90 with 10 to 14 jobs queued.
- `greenspotter sync --check` with 0.22.1: exit 0.
- Planted proof on the branch head (scratch worktree): a finding in each of the 8 directories, for the `doctor` re-export cycle, and `boundaries.own-the-interface` for `rusqlite` in `runner/config.rs`, `libc` in `admission/gate.rs` and `windows_sys` in `admission/decision.rs`. TypeScript: a new two-file cycle in `claude-plugin/hooks` gives one finding per new edge; with the waivers stripped, exactly 35 findings, exit 1.
- `git diff origin/main -- claude-plugin`: 35 added lines, all waivers, in 12 files, nothing else. `scripts/plugin-test.sh`: 626 pass, 6 fail, every failure a 5000 ms timeout in a 10 000-draw property test at load average 63; CI's plugin job is the record.
- `make lint`'s tool check: with greenspotter and ast-grep missing from `PATH`, or fakes printing `greenspotter 0.22.10` and `ast-grep 0.50.0`, it prints one `lint: …` line per tool on stderr and fails in about 1 s. The full `make lint` was not run locally (clippy deferred to CI twice for host load); CI's `lint` job is its record.
- CI's `install greenspotter and ast-grep` step: the 0.22.1 tarball holds `greenspotter-0.22.1-x86_64-unknown-linux-gnu/greenspotter` and its sha256 matches; the ast-grep zip holds `ast-grep` and `sg`, sha256 measured from the 0.51.0 release asset.

## Decision log

- 2026-12-14 — `Programme::paused` moves to `pause.rs` instead of `Held` moving to `load.rs`: `load` also called `pause::held`, so the reviewed cut left the cycle.
- 2026-12-14 — the plugin's TypeScript cycles are waived edge by edge, not fixed and not excluded: the contract has no per-language or per-path cycle scope, a fix is a plugin refactor outside this PR, and dropping `cycles` would undo the decided gate.
- 2026-12-14 — CI and `make lint` check `.`, not `crates`, so they see what the commit gate sees.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,lang:typescript,platform,tui,unix body-sha=d285fbaa3c53 -->
