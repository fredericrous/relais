---
status: done
branch: prog/fleet-orchestrator/rare-fig-shared-state-md-s-renewal-paragraph-says-nothing
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/rare-fig-shared-state-md-s-renewal-paragraph-says-nothing
plan-id: p-01MB3ZZRAREFIG0000000000AA
---
# Renewal and fence paragraphs agree

## Goal

`docs/shared-state.md`'s Renewal paragraph says "nothing is killed" on a lost
lease; its Fence paragraph says the old session gets SIGTERM once. Make both
say the same.

## Non-goals

No code change.

## Steps

Reword the Renewal clause: renewal itself stops no process, and the **Fence**
below says which lost sessions are sent SIGTERM and which are only warned.

## Verification

- Expected: `grep -c "nothing is killed" docs/shared-state.md` prints 0. Actual: 0.
- Expected: the Renewal clause names the Fence, which holds the SIGTERM, terminal-warning and unwritable-marker cases. Actual: read side by side, they agree.

## Implementation review

- implementation-review: approve-with-changes; 3 findings fixed (clause no longer claims every lost session is stopped; Resolution; Verification rows).

## Decision log

- No review panel: a one-clause docs fix.
