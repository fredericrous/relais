+++
type = "research"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais", "skills"]
+++
# Why a wave boundary waits a whole CI cycle, and what can shorten it

## Question

The drive of agents-many-nodes reached effective parallelism 0.49 over 22 tickets. How much of the wall time is the Handoff pull request waiting for CI and merge, and which of these removes most of it: a map-only change that skips the code gate, a Handoff written to the driver's own branch merged later, or a Handoff that lives outside git for the clear and lands with the next ticket?

## Look at

- `homelab` merges of `prog/agents-many-nodes/*` from 2026-11-24 to 2026-11-28 (`git log origin/main --merges`), their PR open and merge times, and the `drive-wave*-handoff` ones.
- The programme skill's wave boundary step 6.
- ADR-0080's rule that the Handoff lands in the repository, never in memory.

## Answer looks like

A table of the wave boundaries with the minutes between the last ticket merge and the next wave's first claim, one cause per row, and a recommendation that keeps the ADR rule or names the amendment it needs.

## Resolution
