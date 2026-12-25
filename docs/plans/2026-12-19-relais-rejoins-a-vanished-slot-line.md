---
status: done
branch: prog/host-slot-admission/t45-relais-slot-line-vanishes
repos: [relais]
ticket: greengate:host-slot-admission/t45-relais-slot-line-vanishes
---
# relais joins the host slot line again when its directory vanishes

## Goal

Destination (host-slot-admission): a job never ends while the line ahead of it
is moving. On 2026-12-19 at 00:13:35Z four waiting runs ended
`admission_wait_exhausted` ("the host slot line could not be read 3 times in a
row: No such file or directory") because `/tmp/greenharness-slots-501` was gone;
it was recreated at 00:13:55Z, 20 s later, by the next `safe_dir` caller.

## Steps

1. `heavy.rs` `take`: when the crate's wait ends `PollFailed` with `NotFound`,
   join again with a fresh `Waiter` (its `safe_dir` makes the directory), up to
   5 times, one `admission_queue_rejoined` decision event each. The tickets
   went with the directory, so the place is lost either way; a failed rejoin or
   a sixth vanishing ends as before (`admission_queue_unreadable`).
2. Tests: a line removed once is rejoined and admitted; a line whose parent is
   read-only cannot be made again: `admission_queue_rejoin_failed`, then
   `Unreadable`. The cap
   of 5 is not tested: a rejoined waiter is granted at once (the vanished
   directory took every other holder), so a line cannot be made to vanish on
   every pause.

decided-by: agent (ADR-0080): relais retries, rather than the remover being
fixed, because no remover in our code was found (see the ticket Resolution).

## Verification

`cargo test -p greenlift-verify --lib host_slots::a_line`, observed: the first
new test's events hold `admission_queue_rejoined` and no
`admission_queue_unreadable`; the second's hold `admission_queue_rejoin_failed`
then `admission_queue_unreadable`, and the stop is `Unreadable { failures: 3 }`.
After the rebase onto main (2026-12-25) and the review fixes, `cargo test -p
greenlift-verify --lib verify::heavy`: 78 passed, 0 failed; ADR-0015 rule 6
amended for the rejoin.
