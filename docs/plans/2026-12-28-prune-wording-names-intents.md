---
status: done
branch: prog/fleet-orchestrator/oaten-fort-prune-wording-in-the-test-comment-and-shared-sta
repos: [relais, relais-fabric]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/oaten-fort-prune-wording-in-the-test-comment-and-shared-sta
plan-id: p-01MAY7H6V4X6PJE5W10C1FX44K
---
# Prune wording names intents

## Review panel
👉 **Decide:** none — approve if the two sentences say what `prune.rs` does.
**Changed by review:** the long-name sentence says both outcomes; the diffs must show the new text; a conformance row.
📍 relais, relais-fabric · 2 phases · 469 words · next: Phase 1: the comment in relais-fabric. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Verdicts:** 4 approve, codex approve-with-changes; 1 carried; words 398 → 469 (×1.18).
📄 Full reviews: [reviews](2026-12-28-prune-wording-names-intents.reviews.md)

## Picture

```
 a finished ticket past 1 MB     its record   its older audit
 -----------------------------   ----------   ----------------------
 alone on its resource           dropped      dropped
 shares it with an event/seat    dropped      kept
 shares it with an intent        dropped      dropped (the intent's
                                              own audit is kept)
 name longer than 1,000 bytes    dropped      kept
```

Each row is what the prune already does; the plan only makes the two texts say it.

## Goal

Two texts about the primary's prune are inexact. A test comment says the prune
"covers names" up to 1,000 bytes, but a longer name only keeps its audit: its
record is dropped. `docs/shared-state.md` does not say what happens to an
intent on the same resource. Make both say what the code does.

## Non-goals

- Any change to `crates/primary/src/prune.rs` or to what a test asserts.
- Describing the batch sizes in `docs/shared-state.md`: it says what a primary
  may drop, not how many tickets one read takes.

## Code review

- relais: none — markdown only
- relais-fabric: none — one test comment, no code

## Phases

- [x] Phase 1 (relais-fabric): the comment above
  `a_ticket_whose_name_the_index_leaves_out_keeps_its_audit` in
  `crates/primary/tests/prune.rs`.
- [x] Phase 2 (relais): the paragraph "A primary may drop a finished ticket's
  record" in `docs/shared-state.md`, and the ticket's Resolution in
  `docs/programmes/fleet-orchestrator/oaten-fort-prune-wording-in-the-test-comment-and-shared-sta.md`.

## Behaviour

1. The comment becomes: "The prune drops the older audit of names up to the
   index's own bound, 1,000 bytes. A longer name loses only its record and keeps all its audit."
2. After the sentence that ends with the parenthesis on the newest row, the paragraph gains: "An intent
   that shares the resource keeps its own audit (`claim_intent`,
   `release_intent`) but does not keep the ticket's. A resource name longer
   than 1,000 bytes keeps all its audit."

Both follow from `prune.rs`: `OPS` lists no intent op, the sharing test reads
`lease` rows, which an intent never has, and `INDEXED` bounds the audit delete
but not the record delete.

## Stock option

None: wording only.

## Verification

| Check | Input | Expected |
|---|---|---|
| intents and long names | `cargo test -p relais-primary --test prune` in relais-fabric | exit 0, `14 passed`, among them `a_shared_resource_keeps_the_audit_of_what_shares_it` and `a_ticket_whose_name_the_index_leaves_out_keeps_its_audit` |
| only a comment moved | `git diff origin/main -- crates` in relais-fabric | only `///` lines change, and the new lines read as Behaviour 1's text (an empty diff fails) |
| the paragraph says it | `git diff origin/main -- docs/shared-state.md` in relais | only the "A primary may drop" paragraph changes, and it gains both sentences of Behaviour 2 |
| conformance | `scripts/conformance.sh <new-scratch-dir>` in relais-fabric (CI's `conformance` job runs it again) | exit 0 |
| ticket | `relais programme check docs/programmes/fleet-orchestrator` | exit 0 |
| gates | each repository's commit gate | passes |

## Verification results

All on 2026-12-28, with both edits in place.

| Check | Observed |
|---|---|
| intents and long names | `14 passed` in 9.15 s, both named tests `ok`; read from the conformance run (codex's finding), not run apart |
| only a comment moved | one file, `crates/primary/tests/prune.rs`: 1 `///` line replaced by the 2 lines of Behaviour 1 |
| the paragraph says it | only the "A primary may drop" paragraph: both sentences of Behaviour 2 added, the rest wrapped again |
| conformance | `scripts/conformance.sh <new-scratch-dir>` exit 0, every `test result` line `0 failed` |
| ticket | `relais programme check docs/programmes/fleet-orchestrator` exit 0 |
| gates | both commit gates passed (26 checks each) |

## Implementation review

- implementation-review, relais tree (opus): approve-with-changes; its one finding, results not recorded, fixed here. 78k, 30 s.
- implementation-review, relais-fabric tree (opus): approve-with-changes; the same finding, fixed here. 23k, 21 s.

<!-- panel: repos=relais,relais-fabric adds= reviewers=backend,lang:rust,tui,unix body-sha=e60b036006c6 -->
