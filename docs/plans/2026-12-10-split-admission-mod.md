---
status: done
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
- [x] Phase 1: split, verify and close the ticket. Paths: `crates/greenlift-admission/src/admission/mod.rs`, `crates/greenlift-admission/src/admission/wire.rs`, `crates/greenlift-admission/src/admission/decision.rs`, `crates/greenlift-admission/src/admission/training.rs`, `crates/greenlift-admission/src/admission/lifecycle.rs`, `crates/greenlift-admission/src/admission/write_lease.rs`, `crates/greenlift-admission/src/admission/reconcile.rs`, `crates/greenlift-admission/src/admission/groups.rs`, `crates/greenlift-admission/src/admission/status.rs`, `crates/greenlift-admission/src/admission/gate.rs`, `crates/greenlift-admission/src/admission/local_gate.rs`, `crates/greenlift-admission/src/admission/native.rs`, `crates/greenlift-admission/src/admission/orphan.rs`, `Makefile`, `.github/workflows/ci.yaml`, `greengate.conf`, `AGENTS.md`, `docs/SPEC.md` (line 910 names a moved wire test), `docs/programmes/relais-modularise/t21-split-admission-mod.md`.

## Decision log
- 2026-12-10: fleet pack refreshed first (`chore(adr)`), as worktree-task
  Start asks.
- 2026-12-10: done in this ticket session, not a relais run: the split is
  iterative (`cargo check` decides each `pub(super)`), and the ticket
  protocol runs the worktree-task loop in the session.
- 2026-12-10: no plan-mode approval: an afk ticket under the approved
  programme (ADR-0080); the panel's recorded verdict is the audit record.
- 2026-12-10: rollback is one `git revert` of the code commit.
- 2026-12-10: DEVIATION: the `greengate.conf` gate line `child-cycles-admission`
  is not added. Pre-commit refused the edit (`greengate.conf changed since it
  was trusted`), and a `greengate trust` is the person's step, which an afk
  ticket cannot take. `make lint` and CI run the check; the gate line is a
  filed follow-up. AGENTS.md is unchanged, since `greengate agents-md`
  generates it from `greengate.conf`.
- 2026-12-10: review delta: a scan of `self.`/`Self::` calls found three
  method-call cycles between children that `check-child-cycles.py` cannot
  see. `depth_of` moved to `decision`; the group journal, `lease_is_stale`
  and `bind_lease_only` moved to `mod.rs` (so `bind_lease_only` is not
  `lifecycle`'s, as Behaviour first said); `CapGroup::of` replaces
  `wire`'s `cap_group`; `LocalGate::admission` stays private with a
  `cfg(test)` accessor for `native`'s tests.
- 2026-12-10: `greenspotter-size` warns on `status()` (154 lines): the
  same function, moved unchanged. Answered as "no change" in the PR
  (ADR-0089); splitting it is outside this file split.

## Verification
- `python3 scripts/check-child-cycles.py crates/greenlift-admission/src/admission`
  → `CYCLES: none`, no `use super::*` in production code; the command is
  added to `Makefile` and `ci.yaml` as for `runner` and `cli` (not to
  `greengate.conf`, and AGENTS.md is unchanged: see the 2026-12-10
  DEVIATION entry in the Decision log).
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

### Observed (2026-12-10, tree after the review delta)
- Per-file `production_lines` loop: exit 0; mod 455, decision 465, lifecycle
  395, local_gate 281, status 270, wire 245, gate 207, reconcile 180, groups
  174, training 117, write_lease 44, native 652, orphan 258 (all ≤ 700).
- `check-child-cycles.py` on `admission/`: `CYCLES: none`; a temporary
  `wire` → `status` import made it exit 1. A scan of cross-child method
  calls: no cycle (listed in the ticket Resolution).
- `check-module-cycles.py`: 54 modules, no cycles.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all
  --check`: clean.
- Test leaf names under pipefail: 171 on origin/main and on the branch,
  `diff` exit 0; `cargo test -p greenlift-admission`: 170 passed, 1 ignored.
- `git diff origin/main --stat -- crates ':!crates/greenlift-admission'`:
  empty.
- `cargo doc -p greenlift-admission --document-private-items`: no
  unresolved link under `admission/`; the two `request` → private-method
  links warn as they did on main.
- Ticket Resolution lists the files, the per-child private items and the
  waivers (none existed).

## Implementation review
- implementation-review (opus): approve after 3 rounds; plan tick, deviation wording, bind_lease_only home and the moved doc fixed; reap_unclaimed out-param deferred (follow-up). ~170k tok.
- backend (sonnet): approve; LocalGate::admission kept private with a cfg(test) accessor; doc paragraph restored. ~105k tok.
- lang:rust (sonnet): approve; crate::admission test imports, depth_of doc; test_support move deliberate: optional, not done. ~107k tok.
- architect (sonnet): approve; CapGroup::of, call cycles broken; deliberate: state shared on purpose (follow-up), two facade edges accepted. ~100k tok.
- platform (sonnet): approve round 1; deliberate: greengate.conf gate line needs the person's trust (follow-up). ~41k tok.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix,platform body-sha=673f089b019b -->
