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

Reword the Renewal clause: renewal itself stops no process, and the fence
below stops the old session once the primary answers it lost.

## Verification

`grep -n "nothing is killed" docs/shared-state.md` prints nothing.

## Decision log

- No review panel: a one-clause docs fix.
