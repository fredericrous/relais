---
status: approved
branch: prog/follow-ups/f352-relais-claim-slug-plan-round-two
repos: [relais]
ticket: decisions:follow-ups/f352-relais-claim-slug-plan-round-two
---
# The claim-slug plan reads as what shipped

## Goal

`docs/plans/2026-12-12-claim-slug-normalised.md` landed with relais#867 before
its round-2 review edits were written in, and `next --from <repo>:<slug>`
(added in the same PR) sits in its Fog instead of its phase and tests. The plan
is edited so its phases, tests and verification name what the code does.

## Phases

### Phase 1 (one PR, relais, docs only)

- In the claim-slug plan: add the `next --from` value parser (`programme_from`)
  to Phase 1, its unit test to the tests list, and its check to Verification;
  move it out of Fog; list the extra paths the parser test carries.

## Verification

`git diff` touches only plan files; the claim-slug plan's Phase 1 and
Verification name `programme_from` and `next_from_reduces_the_slug_half`, and
both resolve in `crates/relais/src/cli/mod.rs`.

## Code review

backend

Omitted profiles: all others (documentation only).
