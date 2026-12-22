---
status: done
branch: prog/follow-ups/f220-slots-viewer-later-work
repos: [relais]
ticket: relais:follow-ups/f220-slots-viewer-later-work
plan-id: p-01MA7943PMCSR0SNNVRNTDFGJ2
---
# Slots viewer: the three pieces Phase 1 left for later

## Review panel

none — approve if dropping `--json` and fixing the Windows warnings by `cfg` gates is what you want.
📍 relais · 1 phase · 1 PR · next: Phase 1. Panel: backend, lang:rust (sonnet).
**Verdicts:** 2 approve-with-changes; 5 applied, 0 carried.

## Picture

```
 left over by #1145                 this ticket
 ------------------                 -----------
 1 relais slots --json      -----> dropped (no consumer, a schema to keep)
 2 11 unmapped paths        -----> features/watch-host-slots.md
 3 Windows-only warnings    -----> cfg gates + `make lint-windows` + a CI step
```

## Goal

Each of the three leftovers is done with a check, or dropped with a reason.

## Decisions

- `--json`: dropped. It was a Non-goal of Phase 1 for lack of a consumer, and none has appeared; `relais programme capacity --json` already answers the machine's question (free slots). A public JSON frame is a schema the project then keeps. It reopens when a script needs holders or the queue.
- Feature file: `features/watch-host-slots.md` names `host_slots.rs`, `slots/`, `tui/`, `stdout.rs` and `outcome.rs`, with one scenario (`cli:relais slots`, bound to the existing `crates/relais/tests/slots_once.rs`) and the viewer's rules.
- Windows lint: the clippy run reported 40-odd items, not the four named, across six crates (items and imports used only by unix code or by unix-only tests). Each is gated `#[cfg(unix)]`, or `#[cfg(any(unix, test))]` where tests use it on every platform; no `allow` or `expect`. A Makefile target `lint-windows` and a step in CI's Linux lint job (mingw for bundled SQLite) keep it clean. The step installs mingw and the target on each run (nothing new is cached beyond the existing `target` cache); its added time is read from the PR's lint job, and the job's timeout is 25 minutes.

## Verification

Observed 2026-12-19, tree after commit 236ed5e93:

- `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings` → clean (it reported errors in six crates before; each run showed the next batch).
- `cargo clippy --workspace --all-targets -- -D warnings` on the host → clean. `cargo test -p relais --bins -- slots tui outcome graph` and `cargo test -p greenlift-core --lib -- protocol fsclone` → pass. The full `cargo test --workspace` did not finish within the host's time limit and was not run to the end; the gates only remove items from a non-unix build.
- The diff adds no `allow(` or `expect(` attribute; Windows runs clippy only, not the tests.
- `cargo test -p greenlift-core --lib --target x86_64-pc-windows-gnu --no-run` → builds. After review the non-unix `relocate_links` keeps the old behaviour (a link into the source root makes the clone unavailable; a tree without one clones), and Windows clippy is clean again.
- Not run: the scratch-commit proof that the CI step fails, and the CI time the step adds (read from the PR's lint job).

## Code review

- relais: none — the backend and lang:rust profiles reviewed this change in four rounds (findings fixed or carried); the last tree differs only by CI wording and this section (left out: unix, tui, architect: no flag, screen or contract changes; the cfg gates only remove unix-only items from the Windows build)

## Phases

### Phase 1: one PR

Files: every file the Windows clippy run flags, across the six crates (the PR description lists them), plus `features/watch-host-slots.md`, `Makefile`, `.github/workflows/ci.yaml`

- The `cfg` gates, the feature file, `make lint-windows` and its CI step.

## Non-goals

- The Phase 2 `orchestrator` herdr space stays in `2026-12-16-slots-viewer.md`.
<!-- panel: repos=relais reviewers=backend,lang:rust body-sha=a17172d9d1bb -->
