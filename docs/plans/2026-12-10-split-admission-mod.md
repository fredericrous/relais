---
status: active
branch: prog/relais-modularise/t21-split-admission-mod
repos: [relais]
adrs: [ADR-0089, ADR-0040, ADR-0080]
ticket: relais:relais-modularise/t21-split-admission-mod
plan-id: p-01M9EJWZAA9HBB9RH8SX9T0MR9
---
# Split admission mod along its jobs

## Review panel
👉 **Decide:** none: approve if child modules of `admission`, each one job with private helpers, answer ADR-0089 without a public path change.
📍 relais · 1 phase · next: Phase 1 (split, verify, F4b, land). Panel: architect, backend, lang:rust, po, tui, unix, platform (sonnet-5-5); codex: not installed.
**Changed by review:** cross-child helpers named `pub(super)`; clippy and the child-cycles gate (wired like runner/cli); test leaf names diffed under pipefail.
**Verdicts:** round 1: 6 approve-with-changes. Round 2: 5 approve, 1 approve-with-changes; platform (new seat) approve-with-changes. 4 carried; words 654 → 843 (×1.29, high findings); remove 0, merge 0.
📄 Full reviews: docs/plans/2026-12-10-split-admission-mod.reviews.md

## Picture
```
 admission/mod.rs   constants, AdmissionState and its private
        |           internals, construction, re-exports
        +-- wire.rs        requests, decisions, outcomes (public vocabulary)
        +-- decision.rs    request, hard limits, disk holds, drain
        +-- training.rs    the Training lease
        +-- lifecycle.rs   bind, heartbeat, wait, release, settle, cancel
        +-- write_lease.rs one writer per worktree
        +-- reconcile.rs   liveness reconcile, escalation, reaping, adopt
        +-- groups.rs      process-group bindings and their reconcile
        +-- status.rs      snapshot, enforcement line, read-only queries
        +-- gate.rs        the Gate trait and GateError
        +-- local_gate.rs  LocalGate, the in-process Gate
        +-- native.rs, orphan.rs (unchanged)
```
Each child is a private `mod` (as `mod native;` is), never `pub mod`, and
holds one `impl AdmissionState` block (as `native.rs` already does) or one
boundary type; the helpers each job uses become private to it.

## Goal
`relais-modularise` t21: `crates/greenlift-admission/src/admission/mod.rs`
holds 2738 non-blank production lines against the programme's 700. Split it
into child modules, one per job, so no file left is over 700, with no
behaviour change and no public path change.

## Non-goals
- No behaviour change, no renamed item, no new public item.
- No change to `native.rs` or `orphan.rs` beyond an import path.
- No test deleted, renamed or merged (ADR-0040): the test count and the
  sorted test leaf names are the same before and after; only module paths
  change as tests move.
- No edit to the programme map or another ticket.

## Code review
- relais: backend, lang:rust, architect, platform (the CI and gate wiring of the child-cycles check; unix and tui left out: no message, flag, stream or exit-code change)

## Behaviour
Nothing a caller sees changes. Every item reachable today as
`greenlift_admission::admission::<Name>` stays reachable at that path through
a named `pub use` from `mod.rs` (no glob re-export); callers in
`crates/relais`, `greenlift-ledger`, `greenlift-report` and
`greenlift-verify` are not edited.

What each split hides (ADR-0089: a split must hide something):
- `wire.rs`: the request, decision and outcome types, with their serde
  helpers (`one_token`, `takes_one_token`) private to it.
- `decision.rs`: `resolve_caller`, `effective_depth`,
  `outstanding_reservations`, the disk probe cache and reservation
  arithmetic. `check_hard_limits`, `admissible`, `admit` and `drain` are
  `pub(super)`: Training (mod.rs:1783-1800), adopt (mod.rs:3204) and
  lifecycle (mod.rs:2535) call them.
- `training.rs`: the holder lookup and dead-holder release.
- `lifecycle.rs` (`bind_checked` is `pub(super)`: Training and adopt call it, mod.rs:1807, 3214): `lease_is_stale`, `bind_lease_only`,
  `remember_stopped`, the settled/terminal memory.
- `write_lease.rs`, `reconcile.rs`, `groups.rs`: their own sweeps and
  escalation ladders.
- `status.rs`: how the snapshot is assembled.
- `gate.rs` / `local_gate.rs`: the trait is the boundary; `LocalGate`'s
  locking and orphan-effect application are private to it.

The Resolution names, per child, the private items no sibling reaches, as
the ADR-0089 evidence.

State internals (`Dispatch`, `Run`, `Session`, `Lifecycle`, `Binding`, ...)
stay in `mod.rs`, private, so every child reads them as before; a helper used
by two children is `pub(super)`, found by `cargo check`, not by guess.

Tests move with the code they test: wire-compatibility tests to `wire.rs`,
the disk TTL tests to `decision.rs`, the Training tests to `training.rs`,
the enforcement-line tests to `status.rs`, the LocalGate round trip to
`local_gate.rs`. The scheduler scenarios that drive request, lifecycle and
reconcile together stay in `mod.rs`'s test module, whose shared helpers
become `pub(super)` so child test modules reuse them. Each file keeps at most
one trailing `#[cfg(test)] mod tests`, as `scripts/check-module-cycles.py`
requires.

No `holds-until:` waiver exists in the file, so none is removed.

## Phases
- [ ] Phase 1: split, verify and close the ticket. Paths: `crates/greenlift-admission/src/admission/mod.rs`, `crates/greenlift-admission/src/admission/wire.rs`, `crates/greenlift-admission/src/admission/decision.rs`, `crates/greenlift-admission/src/admission/training.rs`, `crates/greenlift-admission/src/admission/lifecycle.rs`, `crates/greenlift-admission/src/admission/write_lease.rs`, `crates/greenlift-admission/src/admission/reconcile.rs`, `crates/greenlift-admission/src/admission/groups.rs`, `crates/greenlift-admission/src/admission/status.rs`, `crates/greenlift-admission/src/admission/gate.rs`, `crates/greenlift-admission/src/admission/local_gate.rs`, `crates/greenlift-admission/src/admission/native.rs`, `crates/greenlift-admission/src/admission/orphan.rs`, `Makefile`, `.github/workflows/ci.yaml`, `greengate.conf`, `AGENTS.md`, `docs/SPEC.md` (line 910 names a moved wire test), `docs/programmes/relais-modularise/t21-split-admission-mod.md`.

## Decision log
- 2026-12-10: fleet pack refreshed first (`chore(adr)`), as worktree-task
  Start asks.
- 2026-12-10: done in this ticket session, not a relais run: the split is
  iterative (`cargo check` decides each `pub(super)`), and the ticket
  protocol runs the worktree-task loop in the session.
- 2026-12-10: no plan-mode approval: an afk ticket under the approved
  programme (ADR-0080); the panel's recorded verdict is the audit record.
- 2026-12-10: rollback is one `git revert` of the code commit.

## Verification
- `python3 scripts/check-child-cycles.py crates/greenlift-admission/src/admission`
  → `CYCLES: none`, no `use super::*` in production code; the command is
  added to `Makefile`, `ci.yaml` and `greengate.conf` as for `runner` and
  `cli`, and AGENTS.md regenerated with `greengate agents-md`.
- `python3 scripts/check-module-cycles.py` → passes, and
  `for f in crates/greenlift-admission/src/admission/*.rs; do python3 -I -c 'import runpy,sys,pathlib; m=runpy.run_path("scripts/check-module-cycles.py"); print(sum(1 for l in m["production_lines"](pathlib.Path(sys.argv[1])) if l.strip()), sys.argv[1])' "$f"; done`
  prints every file at ≤ 700 (before: mod.rs 2738, native.rs 652,
  orphan.rs 258).
- `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check` → clean.
- Under `set -o pipefail`, `cargo test -p greenlift-admission --lib -- --list`
  filtered to `: test$` lines, leaf names sorted (`sed 's/.*:://; s/: test$//' | sort`),
  is written to `tests.before` on origin/main (171 tests) and `tests.after`
  on the branch; `diff` of the two exits 0; `cargo test -p greenlift-admission` → green.
- `git diff origin/main --stat -- crates ':!crates/greenlift-admission'` →
  empty (no caller edited).
- The ticket's Resolution lists every file under `admission/` with its `production_lines` count, and states that no `holds-until:` waiver existed to remove.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix,platform body-sha=673f089b019b -->
