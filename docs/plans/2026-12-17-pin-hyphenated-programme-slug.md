---
status: done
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

`cargo test -p greenlift-programme hyphenated` → expected 1 passed, `a_hyphenated_slug_and_ticket_id_are_read_whole`; actual: ok (greenbelay quiet, 9.9s). The assertions compare the whole slug and id, so a split in `ref_heads` or `names_ticket` fails it.

## Code review

- relais: none — a test-only change

## Implementation review

- implementation-review: approve-with-changes; both findings fixed (closure parameter renamed, Verification recorded); candidate ruled fine.
