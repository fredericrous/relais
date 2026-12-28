---
status: active
canonical: homelab:docs/plans/2026-12-28-a-spent-grant-still-books.md
canonical-plan-id: p-01MAYP25DV88J847J3GA5GX8FW
phases: [1]
branch: prog/agents-many-nodes/earthy-dahlia-fall-back-to-a-settle-seat-on-sliceexhausted
ticket: homelab:agents-many-nodes/earthy-dahlia-fall-back-to-a-settle-seat-on-sliceexhausted
---
# A spent grant still books

Pointer: the plan is in homelab. This repository does phase 1: `reserve_for_settle`
falls back to a `settle:<dispatch>` seat when the dispatch's own lease answers
`SliceExhausted`.

## Code review

- relais: backend, lang:rust (unix and tui left out: no command, flag or output changes)
