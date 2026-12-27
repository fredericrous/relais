# Full reviews (reference)

## Round 1
- backend: approve-with-changes (51k, 77 s). bump_waits ignores the ledger; elsewhere free per asking map; closed-slot reason; vacuous dry-run check.
- lang:rust: approve-with-changes (52k, 82 s). reading by budgeted key; Mac starts only; bump_waits; missing tests.
- tui: approve-with-changes (41k, 28 s). sibling-taken map prints no budget line (rejected: the wait cause says it); wording; dry run; code review.
- unix: approve-with-changes (40k, 40 s). dry-run check; elsewhere reading; skipped line for own refusal (rejected: the wait cause says it).

## Round 2
- backend: approve-with-changes (53k). Carried: named budgets judged by the ledger; dry run journals nothing; list drive.rs and bump_waits/tests.rs.
- lang:rust: approve-with-changes (48k). High, applied: closed-slot tests passed without closing. Carried: ledger remainder for every key; assert the report line; list bump_waits/tests.rs.
- backend: approve on the applied edits (14k, then 23k). Carried low: one sentence sits after the wrong clause.

## Codex
approve-with-changes. High, applied: a key absent from the walk must not take another volume's free space (kept the asking map's reading; no new probe).
Carried medium: refresh the demand of answered maps that started nothing, from the ledger.

## Carried into implementation
1. Hand every pass the ledger's remainder for every key; both observe paths use it.
2. A dry run journals nothing: assert the `bump waits` report line.
3. Phase files also: `drive.rs`, `bump_waits/tests.rs`.
4. Demand of an approved map that started nothing after the ledger closed.
