---
status: open
plan-id: p-01M9NS5T9W5MPNA5RBYK3XGWZ1
branch: prog/follow-ups/f97-dispatching-session-slot-test-flake
repos: [relais]
ticket: relais:follow-ups/f97-dispatching-session-slot-test-flake
---
# Make the dispatching-session slot test wait on what it asserts

## Review panel

👉 **Decide:** none — approve if a test-only gate on observed pane lines is the whole fix.
📍 relais · 1 phase · next: the test change and the ticket's Resolution. Panel: backend, lang:rust, unix, tui (sonnet).
**Changed by review:** Holder test named (`behind`), capture writer named, move gate bounded by the stall window, load recorded.
**Verdicts:** 4 approve or approve-with-changes in round 2; 8 low carried (writer is a `Write` newtype, which clock the stall window runs on, dedupe a clause); words 275 → 437 (×1.6); remove 0, merge 0.

## Goal

`host_slots::the_dispatching_session_moves_its_relais_job_ahead_and_no_other_can`
fails under host load (4 of 16 direct runs beside 6 `yes` burners): the first
announced place is 0, not 2.

## Cause

A waiter's poll that misses the admission flock returns an empty `Queue`
(position 0, no holders): a sibling test's forked child can hold that lock
until it execs (f54's cause). The wait announces that placeholder as place 0.
The test moves the job on sleep 3 whether or not a poll has read the queue,
and releases the holder 3 waits later, so under load the pane's first line is
a placeholder 0 and the real 2 never appears before the move.

## Approach

Test only, in `crates/greenlift-verify/src/verify/heavy/tests.rs`; no assertion
is loosened beyond ignoring placeholder lines (no named holder):
- capture the wire the events go to (a shared `Arc<Mutex<String>>` writer given to `Wire::to`, which flushes every line, so the sleeper can parse it mid-wait; "naming a holder" is the event's `behind` field (a string), read as JSON, not rendered text); the sleeper moves the job only once a
  place-2 line naming a holder was announced, and releases the holder only once
  a place-0 line naming a holder was announced (the `number >= 3` floor, the `moved.is_none()` guard and the 400-wait backstop stay; if no holder-naming line ever appears the backstop releases and the asserts fail printing the captured wire, never a hang);
- the final places check reads only lines naming a holder, filtered before all three assertions (first is 2, contains 0, 2s then only 0s).
Each wait that does not release the holder also sleeps 20 ms of real time
(the manual clock spends none), so a sibling's forked child can exec and let
go of the admission lock, and the 400-wait backstop spans about 8 s (added
at implementation review). If no place-2 line naming a holder ever comes, the
backstop releases the holder, the wait ends when its budget runs out
(`Exhausted(Total)`), and the test fails with the captured wire in its
message, never a hang. The placeholder filter is the only
loosening: a line naming no holder is no sample of the queue.
Production code is unchanged: a try of keeping the last place on a lock miss
broke two other wait tests under load and is not made.

## Phases

- Phase 1 — `crates/greenlift-verify/src/verify/heavy/tests.rs` and `docs/programmes/follow-ups/f97-dispatching-session-slot-test-flake.md`: the test change and the ticket's Resolution.

## Verification

- Before: 4 red of 16 under f54's harness (6 `yes` burners, direct runs). After: 0 red of 16, run twice under the same load. With the move withheld, the test fails with the wire in its message, not a hang.
- `cargo test -p greenlift-verify --lib -- verify::heavy` green.

## Non-goals

No production change.

## Code review
- relais: backend, lang:rust, unix (tui left out: no output change)

<!-- panel: repos=relais -->
