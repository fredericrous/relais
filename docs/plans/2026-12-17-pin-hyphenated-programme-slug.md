---
status: active
branch: prog/follow-ups/f191-programme-claim-hyphenated-slug-test
repos: [relais]
ticket: relais:follow-ups/f191-programme-claim-hyphenated-slug-test
---
# Pin a hyphenated programme slug and ticket id in a unit test

## Goal

Every test of `branch_plan` and `ref_heads` uses short slugs and ids
(`p`, `t2`). Add one whose slug and id both contain hyphens
(`follow-ups`, `f248-some-slug`), failing if either is split.

## Steps

1. In `load.rs` tests, one test builds a `prog/follow-ups/f248-some-slug`
   branch with a plan naming its ticket, asserts `branch_plan` answers `Named`
   and `ref_heads` returns the whole id as the ticket, and that a prefix id
   or prefix slug matches nothing.

## Verification

`cargo test -p greenlift-programme hyphenated`.

## Code review

- relais: none — a test-only change
