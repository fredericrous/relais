---
canonical: decisions:docs/plans/2026-12-07-programmes-approval-covers-ticket-previews.md
canonical-plan-id: p-01M9943DWX3ZP81DZ29MFWXGW3
phases: [4]
status: done
---
Part of [A programme's approval covers its tickets' previews](https://github.com/fredericrous/decisions/blob/main/docs/plans/2026-12-07-programmes-approval-covers-ticket-previews.md)
(ADR-0098). This repository carries Phase 4: the `programme` skill's Drive
no longer holds a UI ticket for a missing `evidence:` preview.

## Code review
- relais: none — markdown only (one skill sentence)

## Implementation review

- round 1: approve, no findings.
- delta (fleet pack refresh bringing ADR-0098): approve; checked `git diff --stat` is only the pack and HEADS, and `greentopo heads --write` is idempotent.

## Verification

- `grep -rn 'no \`evidence:\` preview' claude-plugin` → no hits.
- `greentopo resolve work.programme-map` → decisions:ADR-0098.
- pre-commit cargo-test passed on the skill commit.
