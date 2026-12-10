---
canonical: decisions:docs/plans/2026-12-09-skip-local-tests-relais-greengate-greenbelay.md
phases: [3]
status: done
---
Part of [Skip local tests in relais, greengate, greenbelay](https://github.com/fredericrous/decisions/blob/main/docs/plans/2026-12-09-skip-local-tests-relais-greengate-greenbelay.md).

## Code review

- relais: none — config and markdown only

## Implementation review

- round 1: approve (60k, 41 s); comment rewrap fixed.
- rounds 2-4 (30k/71k/25k): approve-with-changes; declaration kept under the skip and relais.toml names the full id (person's choice); profile comment now says the test stamp serves relais alone; plan amendment lands in decisions first.
- rebased round (58k, 43 s): approve; then CI failed on the pinned policy hash, moved deliberately (eleventh time): approve-with-changes (25k), its step for the person recorded in the decisions plan.
