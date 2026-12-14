---
status: active
branch: prog/arch-dep-checks/t14-pr2a-run-ledger
repos: [relais]
adrs: [ADR-0056, ADR-0054]
ticket: decisions:arch-dep-checks/t14-relais-ports-build
plan-id: p-01M9T7K0NSTE5CBP9PR46TQNHW
---
# Relais ports build, PR 2a run-ledger port

## Review panel

👉 **Decide:** none — approve if the ports and their value types may land first, with the `RunConfig` switch the next PR.
📄 Full reviews: below.
📍 relais · 1 phase · next: implement, review, land. Panel: architect, backend, rust, po, tui, unix (sonnet-5-5); codex: not installed.
**Changed by review:** `LedgerClock` instead of a `Clock` supertrait; `Ledger::method(self, ..)` forwarding with a dyn round-trip test; coverage and flip checks.
**Verdicts:** round 1: 1 rework (rust, fixed), 4 approve-with-changes, 1 approve; round 2: 2 approve-with-changes carried; 6 carried; words 639 → 852 (×1.33, fixes exempt); remove 0, merge 0.

## Picture

```
 before                          after (this PR)
 RunConfig.ledger: &Ledger       RunConfig.ledger: &Ledger (unchanged)
                                 greenlift-ports: RunRecords, UsageBooks,
                                   TransitionLog, EvidenceLog, LedgerClock
                                   -> RunLedger
                                 impl RunLedger for Ledger (no consumer)
```

The picture shows the port traits and their value types arriving in `greenlift-ports` with the ledger implementing them, and no consumer switched.

## Goal

PR 2a of the decided ports rewrite (decisions `docs/plans/2026-12-13-relais-ports-rewrite.md`), taken at the split its Risks section names: ports and implementation first, the `RunConfig` switch after. It adds `RunRecords`, `UsageBooks`, `TransitionLog`, `EvidenceLog` and the bundle `RunLedger` to `greenlift-ports`, moves the value types their signatures name into that crate (the ledger re-exports them), implements them for `Ledger`, and adds a compile-only object-safety check. It also lands the two items carried from PR 1's review: `BackendError` gets `#[non_exhaustive]` and a constructor, and `LedgerError::Busy` is documented against `Backend { busy }`.

## Why the split

The census, taken from the compiler (`RunConfig.ledger: &dyn RunLedger` with an empty trait, `cargo check -p relais --all-targets`): 57 distinct ledger methods fail, 154 errors, in runner files of 2a (`attempt`, `scheduler`, `engine`, `launch`, `baseline`), of 2b (`preflight`, `evidence`, `verification`, `home_drift`, `workspace_ops`) and of PR 3 (`holdouts`, `review/*`, `intent_of_run`). By ledger source: runs 15, usage 9, transitions 2, evidence 3, snapshot 1, check_timings 1, clock 2 (`clock`, `now`), and satellites: holdout definitions/counts/confirmations 10, review/review_parts 8, successor 1, task_types 1, sessions 2, admission 1, trust 1. Flipping the field forces the satellite methods onto a port in the same PR, which widens 2a into 2b and 3. So this PR builds the run-owned half (the 31 methods of runs, usage, transitions, evidence, snapshot, check_timings, plus the 2 clock methods in `LedgerClock`, 33 in all) and the consumer switch is the next PR, with the satellite traits.

## Non-goals

- No consumer changes; `RunConfig.ledger` stays `&Ledger`. The 5% end-to-end timing gate belongs to the switch PR: nothing here is dispatched through a vtable.
- No satellite trait (`HoldoutLedger`, `ReviewLedger`, `SuccessionLedger`, `LearningLedger`, `SessionLedger`): PR 3 onward.
- No schema, command-line or output change.

## Outcome and rollback

No operator-visible change. Roll back if any test changes result, the workspace stops compiling, or any error message changes. The follow-up that closes this one is the switch PR (`RunConfig` flip with the satellite traits), in the same programme; unswitched ports are reverted as dead code.

## Code review

- relais: backend, lang:rust, architect (no output, process or CI change)

## Behaviour

- Traits, by ledger source file: `RunRecords` (runs: 15 methods), `UsageBooks` (usage: 9), `TransitionLog` (transitions: 2), `EvidenceLog` (evidence 3, snapshot 1, check timing 1). `RunLedger: RunRecords + UsageBooks + TransitionLog + EvidenceLog + LedgerClock` with a blanket impl. `LedgerClock { fn now(&self) -> String; fn clock(&self) -> Arc<dyn Clock>; }` is a new trait: `Clock` is `Send + Sync` and `Ledger` is `!Sync`, so `Clock` cannot be a supertrait. Signatures are the ledger's own, so `Ledger`'s impl forwards by a macro-free delegation written `Ledger::method(self, ..)`, so a renamed or privatised inherent method fails to compile instead of recursing into the trait method. Every method is non-generic, so object safety holds by construction.
- Value types moved verbatim into `greenlift-ports` (move-only): `ChildRun`, `ChildOf`, `CandidatePublication`, `LiveDispatch`, `UsageEvent` with `CostKind`, `Booking`, `EvidenceOrigin`, `VerificationSnapshot`, `CheckTimingRow`. Each depends only on `greenlift-core`; the ledger re-exports each, so no consumer path changes.
- `thread::scope` and `!Sync`: `&dyn RunLedger` without `+ Sync` has the profile of `&Ledger` (a rusqlite `Connection` is `Send`, not `Sync`), so nothing new crosses a thread; the switch PR's compile is the proof.
- Object safety: a test in `greenlift-ports` narrows a `&dyn RunLedger` to its parts at compile time (a stub of 33 methods would only restate the traits), and one in the ledger proves the blanket impl for `Ledger`: coerces `&Ledger`, then calls every trait method through `&dyn RunLedger` on a real `Ledger`, reading back through the inherent call where the ledger has a reader (a recursive forwarding body would overflow the stack; write-only methods are shown to forward and succeed). Types move with their `Display`, `Debug` and serde derives unchanged, to `crates/greenlift-ports/src/run_ledger.rs`. A test pins the `Display` of `BackendError` and `LedgerError::Busy` and the constructor.

## Verification

- `cargo check --workspace --all-targets` and `cargo clippy --workspace --all-targets -- -D warnings` clean.
- `cargo test -p greenlift-ledger -p greenlift-ports` and, at the push gate, `cargo test --workspace`: no result changes.
- `scripts/check-move-only.py` on the move commits; `scripts/check-module-cycles.py` no cycles.
- `rg 'impl RunLedger for Ledger'` finds one impl; the object-safety tests pass.
- Coverage: each of the 31 `pub fn` of `Ledger` in runs, usage, transitions, evidence, snapshot and check_timings that the census names appears in exactly one of the four traits, and `clock` and `now` only in `LedgerClock`; the diff of each list is empty.
- A throwaway flip of `RunConfig.ledger` to `&dyn RunLedger` leaves no error naming a run-owned method; the remaining errors are satellite ones (count recorded in the PR body). `cargo test --workspace` pass count equals base.

## Phases

- [x] Phase 1 — traits, moved value types, impl, object-safety tests, carried PR 1 items: `crates/greenlift-ports/src/lib.rs`, `crates/greenlift-ports/src/run_ledger.rs`, `crates/greenlift-ports/src/error.rs`, `crates/greenlift-ledger/src/lib.rs`, `crates/greenlift-ledger/src/run_ledger.rs` (the forwarding impl), `crates/greenlift-ledger/src/error.rs` (its `BackendError { .. }` literal moves to the constructor), `crates/greenlift-ledger/src/runs.rs`, `crates/greenlift-ledger/src/usage.rs`, `crates/greenlift-ledger/src/transitions.rs`, `crates/greenlift-ledger/src/evidence.rs`, `crates/greenlift-ledger/src/snapshot.rs`, `crates/greenlift-ledger/src/check_timings.rs`

## Decision log

- 2026-12-14 — split at the `RunConfig` change, on the compiler census above (57 methods, three PR groups).
- 2026-12-14 — no `+ Sync` on the port: `Ledger` is `!Sync` today.
- 2026-12-14 — `RunLedger` has a fifth part, `LedgerClock`, because `Clock` is `Send + Sync` and a ledger is not (rust seat, round 1).
- 2026-12-14 — implementation review: the dyn round-trip test was widened to every one of the 33 methods; `RoutedBy`-style untyped arguments (`finish_dispatch(&str)`, `stop_reason: String`) and `Actor::from_stored`/`LEGACY_ACTORS` in the ports crate are carried to the switch PR and PR 7.

## Full reviews (reference)

- architect (approve-with-changes): `BackendError` literal in the ledger error file, `Clock` tie, delegation form, destination file per type. Applied.
- backend (approve-with-changes, then approve): coverage list, `Clock` location, delegation; round 2: 31 + 2 = 33 count, picture. Applied. Carried: Goal wording ("compile-only", `LedgerClock` in the Goal list).
- lang:rust (rework, then approve-with-changes): `Clock` is `Send + Sync` so it cannot be a supertrait; recursion guard; dyn round trip. Applied. Carried: `LedgerClock` impl and signatures in the coverage line, a pinned `!Sync` note (doc comment on `RunLedger` records it), the exact flip command.
- po (approve-with-changes): flip check, follow-up named. Applied. Carried: diff-size estimate, timing baseline.
- tui (approve-with-changes): `Display` pins. Applied.
- unix (approve): none.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=2278e80416c0 -->
