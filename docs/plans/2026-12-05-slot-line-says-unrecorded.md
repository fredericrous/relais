---
ticket: greengate:follow-ups/f52-relais-says-unrecorded
branch: prog/follow-ups/f52-relais-says-unrecorded
repos: [relais]
status: done
---
# The slot line says unrecorded

## Code review

- relais: none — a one-word change to a wait line, with its test

## Verification

- `slots::behind` with `Queue { unknown: 2 }` → `2 unrecorded`; with no holders and none unknown → `None` (`a_held_slot_with_no_record_is_named_unrecorded`).

## Plan

`behind()` in `verify/heavy.rs` prints `N unrecorded` (greengate 6.13, f32) instead of `N unknown (old client)`. No dependency bump: `Queue.unknown` is unchanged in `greenharness-slots`; only the word differs. Non-goal: the held-marker refusal hint (f46).

## Implementation review

- implementation-review: approve; no findings; 33k tokens, 28 s. Observed: `a_held_slot_with_no_record_is_named_unrecorded` passes (2 unrecorded; empty queue None).
