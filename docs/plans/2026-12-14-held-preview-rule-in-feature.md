---
status: approved
branch: prog/follow-ups/f134-held-preview-rule-in-feature
repos: [relais]
adrs: []
programme: docs/programmes/follow-ups
ticket: relais:follow-ups/f134-held-preview-rule-in-feature
---
# The programme-tickets feature states the held-preview relaunch rule

## Plan

One step: add a Rule to `features/work-programme-tickets.md` saying that a
drive relaunches, once per ticket, a `HELD` event whose reason names a preview
when the ticket's branch has no plan naming the ticket, and that a held preview
with a plan naming the ticket is held as before (f80, ADR-0098). Close f134.
No code changes. Verification: the conformance feature check passes.

## Verification

The commit gate ran its checks (25 passed, no failure) on the feature file and ticket; the push gate reruns them. The Rule was reviewed against drive.rs (preview_without_plan) by implementation-review.
