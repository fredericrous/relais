---
status: active
branch: prog/arch-dep-checks/t14-relais-ports-build
repos: [relais]
adrs: [ADR-0056, ADR-0054]
ticket: decisions:arch-dep-checks/t14-relais-ports-build
plan-id: p-01M9RYWZT37ZM2X4XP5SD1XW6J
---
# Relais ports build, PR 0 hygiene

## Review panel

👉 **Decide:** none — approve if PR 0 stays hygiene, with no port or contract.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, unix, tui (sonnet-5-5); codex: not run.
**Changed by review:**  named; four observable checks added; lib.rs and Cargo.lock listed.
**Verdicts:** round 1: 4 approve-with-changes; round 2: 1 approve, 3 approve-with-changes (low, carried); 5 carried; words 283 → 391 (×1.38, fixes exempt).
📄 Full reviews: [2026-12-14-relais-ports-build-pr0.reviews.md](2026-12-14-relais-ports-build-pr0.reviews.md)

## Picture

```
 before: routing --Command::new("git")--> git
         verify --dep--> ledger (unused)
 after : routing --core git_command--> git
         verify (no ledger dep)
 cli: decision_record.rs -> + decision_proof.rs
```

The picture shows the three hygiene moves: git calls through the core helper, the dead dependency dropped, and the proof reader split out.

## Goal

Build the first of the eleven relais PRs of the decided ports rewrite (decisions `docs/plans/2026-12-13-relais-ports-rewrite.md`, PR 0): the hygiene that lets later PRs move code without noise. It changes no behaviour except the `GIT_*` scrub on `routing/learn/revert.rs`, in its own commit with a test. PRs 0b to 8 remain; this session pushes a handoff for them.

## Non-goals

- No port, no new crate, no contract: PR 0b onward.
- Test-only `Command::new("git")` sites, `git --version` and the global-config read in `doctor/machine.rs` (no repository directory) stay as they are.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

- `greenlift-verify` no longer depends on `greenlift-ledger` (it never used it).
- Non-test git calls in `greenlift-routing` (`learn/revert.rs`, `learn/salvage.rs`, `router/gate.rs`) build on `greenlift_core::git::git_command`, which removes `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY` and `GIT_ALTERNATE_OBJECT_DIRECTORIES`. `revert.rs` lacked the last two; a unit test pins all five. Each call site keeps its own `stdin(Stdio::null())`. The helper also sets `GIT_OPTIONAL_LOCKS=0`, so `revert.rs` gains it too; its git calls are writes that take their own lock, so none depends on the optional index refresh.
- `cli/decision_record.rs` loses the stdin proof reader, which moves unchanged to `cli/decision_proof.rs`; `decide.rs` and `feedback.rs` import it from there; the module is private to the `relais` crate (no `pub` item outside `cli`). Messages and exit codes are unchanged.
- `relais.toml` and `Makefile` stop naming a gate count.

## Verification

`cargo test --workspace` and `make lint` (clippy, fmt, module and child cycle scripts) green, plus these checks:
- `cargo tree -p greenlift-verify | grep -c greenlift-ledger` prints 0.
- The `revert.rs` unit test fails when any of the five `env_remove` calls is deleted.
- `relais decide --proof-stdin` fed one fixed malformed frame, run on `main` and on the branch, gives byte-identical stderr and exit code (`diff` empty).
- `grep -nE '[0-9]+ gates' relais.toml Makefile` returns nothing, and no script parses the removed text.

## Phases

- [x] Phase 1 — hygiene: `crates/greenlift-verify/Cargo.toml`, `crates/greenlift-verify/src/lib.rs` (doc comment), `Cargo.lock`, `crates/greenlift-routing/src/learn/revert.rs`, `crates/greenlift-routing/src/learn/salvage.rs`, `crates/greenlift-routing/src/router/gate.rs`, `crates/relais/src/cli/decision_record.rs`, `crates/relais/src/cli/decision_proof.rs`, `crates/relais/src/cli/decide.rs`, `crates/relais/src/cli/feedback.rs`, `crates/relais/src/cli/mod.rs`, `crates/relais/src/cli/ctx.rs` (its home-drift file list gains the new module), `relais.toml`, `Makefile`

## Verification record

- `cargo test --workspace --no-fail-fast`: every test passes except `programme_launch::a_greenbelay_that_hangs_is_stopped_at_the_deadline` (14.7 s under a load average of 160); alone it passes (15.4 s). The first run failed `cli::ctx` `every_cli_file_is_counted` until `decision_proof.rs` joined its list; fixed.
- `make lint`: ok (1131 s). Carried: `greenspotter-size` warns on three pre-existing long functions in the touched files (`decide.rs`, `feedback.rs`, `revert.rs`), warn-only.
- `cargo tree -p greenlift-verify --depth 1` lists no `greenlift-ledger`: count 0.
- `git_command_scrubs_every_redirecting_git_variable` passes; it reads `Command::get_envs()` on the `revert.rs` wrapper.
- `grep -nE '[0-9]+ gates' relais.toml Makefile` returns nothing. `Stdio::null` counts: `revert.rs` 1, `salvage.rs` 3, `gate.rs` 0 (it never set one).
- `relais decide --proof-stdin` before/after diff: not run: a plugin hook refuses `relais decide` in Bash (ADR-0004). The reader moved verbatim; three reviewers diffed the text, the 64 KiB cap and the outcome.
- `gate.rs` and `salvage.rs` also gain the full `GIT_*` scrub and `GIT_OPTIONAL_LOCKS=0` (reviewers' note); `salvage.rs` sets `GIT_INDEX_FILE` after the helper's removal, so the scratch index wins.

## Implementation review

- implementation-review: approve-with-changes; plan ticked, verification recorded, `ctx.rs` listed; 3 candidates fine; Goal wording carried (Behaviour names all three sites).
- backend, unix: approve-with-changes (low): a `gate.rs` test and a `get_envs` check on `salvage.rs` ordering are optional; carried.
- lang:rust, tui: approve; refusal wording could name the producer, a later PR.

## Outcome

PR 0 of 11 lands here. Next: PR 0b (adr-lint spike and partial contract; adr-lint is not installed on this host, so the spike needs it installed first), then PR 1 onward per decisions `docs/plans/2026-12-13-relais-ports-rewrite.md`.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,unix,tui body-sha=20bcb99e87c3 -->
