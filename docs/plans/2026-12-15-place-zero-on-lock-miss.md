---
status: approved
branch: prog/follow-ups/f156-place-zero-on-admission-lock-miss
repos: [relais]
ticket: relais:follow-ups/f156-place-zero-on-admission-lock-miss
---
# A lock-missed poll no longer tells the pane "place 0"

## Picture

```
before: poll misses flock -> Queue::default (waiting 0) -> pane: "place 0"
after:  poll misses flock -> waiting 0 and a real place known -> pane: that place again
```

## Phases

### Phase 1: hold the last real place

- In `crates/greenlift-verify/src/verify/heavy.rs`, `take`: a `Pause::Waiting` queue with `waiting == 0` (a real queue counts this waiter, so it is the lock-miss placeholder) re-announces the last real `(position, behind)`. Before any real place was read, behaviour is unchanged.
- Verified under f54's harness (6 `yes` burners, `xargs -P 4`, 16 runs): 73 passed and 1 failed per run, the one being `cargo_pins_the_host_slot_for_tests` (red by design, f48); the f97 dispatching test 16 of 16 ok. Run again on the final commit (helper extracted): the same, 16 of 16. The unit test is ok on that commit.
- A unit test (`a_lock_missed_poll_repeats_the_last_real_place`) feeds real 2 of 3, a miss, real 1 of 2, a miss and expects the told places 2, 2, 1, 1; `placed` is the pure helper holding the choice.

## Goal
The pane is never told a placeholder place after it has read a real one.

## Code review
architect
