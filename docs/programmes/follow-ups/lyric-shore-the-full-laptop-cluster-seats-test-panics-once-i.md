+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# The full laptop cluster seats test panics once in lease_in

## Question

`a_full_laptop_leaves_the_cluster_seats_free` (`crates/relais/tests/programme_capacity.rs:806`) panicked once in `lease_in` (`:171`, `a fixed sizing with a free slot admits`) on the t56 rebase and passed on the next run of the same tree. A fixed sizing with a free slot should always admit: either the test reads shared host state, or the admission is racy.

It failed again on 2026-12-25 on `test (macos-15-intel)` for #1412, which does
not touch the test or its helper: CI run 51840090743, job 160268923833, and again
in job 160309232909. It also failed on `main` the same day, job 160264381468.
The queue it read was empty, `Queue { position: 0, waiting: 0, holders: [] }`. That
is what a poll returns when it misses the admission lock (f156), so a lock miss
is the first cause to check, before a full slot.

## Look at

- `crates/relais/tests/programme_capacity.rs:157` (`lease_in`) and `:806`.
- What the test shares with other tests or the real host (load, slots, clock) that could make the slot read busy.
- t56 (#1396), which added cluster seats to capacity.

## Answer looks like

- The cause, shown by a forced run or a written account of what was tried.
- A fix that removes the race, not a retry.
- 50 runs in a row pass under load.

## Resolution

gist: a sibling test's forked child held a copy of the slots `admission` flock, so the next lease's poll missed it; the file now starts no child while a lease is taken.

2026-12-26. The test takes three leases in a row, the only place that polls
one slot directory again at once. Each poll holds the slots crate's `admission`
flock for a moment. A child that another test forks in that moment gets a copy,
which keeps the lock until the child execs, and the next poll then returns the
empty `Queue::default()`. No host state is shared, and no slot was full.

Forced on `main`'s code: 6 of 50 runs of the whole test binary red under six
CPU burners, 4 at a time, each with that empty queue.

Fixed in `crates/relais/tests/programme_capacity.rs`, with no retry: a static
`RwLock` is held for reading while a child starts (`start`, the one place that
spawns) and for writing while `lease_in` polls. The new test
`slots_are_granted_in_a_row_while_children_start` is red 40 of 40 without the
guard. With it, 50 of 50 whole-binary runs in a row pass under
`scripts/under-load.sh 6`. Plan:
`docs/plans/2026-12-26-lease-without-forked-lock-copies.md`.
