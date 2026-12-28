# Full reviews: Stranded pass finishes one PR

| Round | Seat | Verdict | Findings | Tokens | Time |
|---|---|---|---|---|---|
| 1 | backend | approve-with-changes | 1 high, 3 medium, 1 low | 75k | 126 s |
| 1 | lang:rust | approve-with-changes | 2 high, 4 medium, 1 low | 69k | 64 s |
| 1 | tui | approve-with-changes | 2 medium | 40k | 34 s |
| 1 | unix | approve-with-changes | 1 high, 2 medium, 1 low | 70k | 58 s |
| 2 | backend | approve-with-changes | 1 high (rejected), 2 low | 45k | 52 s |
| 2 | lang:rust | approve-with-changes | 1 high | 47k | 56 s |
| 2 | tui | approve | none | 26k | 17 s |
| 2 | unix | approve | none | 30k | 26 s |
| final | codex | approve-with-changes | 1 high, 1 medium | - | - |
| final | backend | approve | none | 30k | 22 s |

## Rejected

- backend round 1 #5 (the picture omits the contained rule): the picture shows one idea, the rotation.
- lang:rust round 1 #5 (an unread containment is `Unknown`): a PR opened between the fetch and the
  list has no local object; every rebase of the pass would stop and fail, to save one CI round.
- backend round 2 #1 (a failed PR listing drops the PR in flight): `repository.rs` returns on
  `forge_error` before `pass::run`. Backend agreed on the final round.

## Carried into implementation

- backend round 2 #3: the `mod turn` line in `stranded.rs` lands with Phase 1.
- codex #2: a pass killed after origin took the push, before the rebase is recorded, loses the
  inherited review. Store the rebase record once the new head is known and before the push; a record
  whose push never happened names a head no branch has, and changes nothing.
