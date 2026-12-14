---
status: active
branch: prog/arch-dep-checks/t14-pr2a-run-ledger
repos: [relais]
adrs: [ADR-0056, ADR-0054]
ticket: decisions:arch-dep-checks/t14-relais-ports-build
---
# Relais ports build, PR 2a run-ledger port

## Picture

```
 before                          after (this PR)
 RunConfig.ledger: &Ledger       RunConfig.ledger: &Ledger  (unchanged)
                                 greenlift-ports: RunRecords, UsageBooks,
                                   TransitionLog, EvidenceLog  -> RunLedger
                                 impl RunLedger for Ledger  (no consumer yet)
```

The picture shows the port traits and their value types arriving in `greenlift-ports` with the ledger implementing them, and no consumer switched.

## Goal

PR 2a of the decided ports rewrite (decisions `docs/plans/2026-12-13-relais-ports-rewrite.md`), taken at the split its Risks section names: ports and implementation first, the `RunConfig` switch after. It adds `RunRecords`, `UsageBooks`, `TransitionLog`, `EvidenceLog` and the bundle `RunLedger` to `greenlift-ports`, moves the value types their signatures name into that crate (the ledger re-exports them), implements them for `Ledger`, and adds a compile-only object-safety check. It also lands the two items carried from PR 1's review: `BackendError` gets `#[non_exhaustive]` and a constructor, and `LedgerError::Busy` is documented against `Backend { busy }`.

## Why the split

The census, taken from the compiler (`RunConfig.ledger: &dyn RunLedger` with an empty trait, `cargo check -p relais --all-targets`): 57 distinct ledger methods fail, 154 errors, in runner files of 2a (`attempt`, `scheduler`, `engine`, `launch`, `baseline`), of 2b (`preflight`, `evidence`, `verification`, `home_drift`, `workspace_ops`) and of PR 3 (`holdouts`, `review/*`, `intent_of_run`). By ledger source: runs 15, usage 9, transitions 2, evidence 3, snapshot 1, check_timings 1, clock 2 (`clock`, `now`), and satellites: holdout definitions/counts/confirmations 10, review/review_parts 8, successor 1, task_types 1, sessions 2, admission 1, trust 1. Flipping the field forces the satellite methods onto a port in the same PR, which widens 2a into 2b and 3. So this PR builds the run-owned half (the 33 methods of runs, usage, transitions, evidence, snapshot, check_timings) and the consumer switch is the next PR, with the satellite traits.

## Non-goals

- No consumer changes; `RunConfig.ledger` stays `&Ledger`. The 5% end-to-end timing gate belongs to the switch PR: nothing here is dispatched through a vtable.
- No satellite trait (`HoldoutLedger`, `ReviewLedger`, `SuccessionLedger`, `LearningLedger`, `SessionLedger`): PR 3 onward.
- No schema, command-line or output change.

## Outcome and rollback

No operator-visible change. Roll back if any test changes result or the workspace stops compiling.

## Code review

- relais: backend, lang:rust, architect (no output, process or CI change)

## Behaviour

- Traits, by ledger source file: `RunRecords` (runs: 15 methods), `UsageBooks` (usage: 9), `TransitionLog` (transitions: 2), `EvidenceLog` (evidence 3, snapshot 1, check timing 1). `RunLedger: RunRecords + UsageBooks + TransitionLog + EvidenceLog + Clock` with a blanket impl; `now`/`clock` come from `Clock`. Signatures are the ledger's own, so `Ledger`'s impl forwards by a macro-free delegation that calls the inherent method (inherent methods win over trait methods in resolution, so there is no recursion).
- Value types moved verbatim into `greenlift-ports` (move-only): `ChildRun`, `ChildOf`, `CandidatePublication`, `LiveDispatch`, `UsageEvent` with `CostKind`, `Booking`, `EvidenceOrigin`, `VerificationSnapshot`, `CheckTimingRow`. Each depends only on `greenlift-core`; the ledger re-exports each, so no consumer path changes.
- `thread::scope` and `!Sync`: `&dyn RunLedger` without `+ Sync` has the profile of `&Ledger` (a rusqlite `Connection` is `Send`, not `Sync`), so nothing new crosses a thread; the switch PR's compile is the proof.
- Object safety: a test in `greenlift-ports` coerces a stub to `&dyn RunLedger`, and one in the ledger coerces `&Ledger`.

## Verification

- `cargo check --workspace --all-targets` and `cargo clippy --workspace --all-targets -- -D warnings` clean.
- `cargo test -p greenlift-ledger -p greenlift-ports` and, at the push gate, `cargo test --workspace`: no result changes.
- `scripts/check-move-only.py` on the move commits; `scripts/check-module-cycles.py` no cycles.
- `rg 'impl RunLedger for Ledger'` finds one impl; the object-safety tests pass.

## Decision log

- 2026-12-14 — split at the `RunConfig` change, on the compiler census above (57 methods, three PR groups).
- 2026-12-14 — no `+ Sync` on the port: `Ledger` is `!Sync` today.
