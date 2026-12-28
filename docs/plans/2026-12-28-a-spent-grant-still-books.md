---
status: done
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

## Verification

- `cargo test -p greenlift --lib coordinator::seats` → 37 pass; `make lint` → exit 0.
- With the new match arm removed, and with the lease dropped in it → both new tests fail.

## Implementation review

- implementation-review: approve-with-changes (114k, 51 s). Fixed: the results and the knob's name are recorded.
- backend: approve (76k, 73 s).
- lang:rust: approve-with-changes (65k, 57 s). Deliberate: the fake's `slice()` ignores the grant, as the real client does (always `Unbounded`).
