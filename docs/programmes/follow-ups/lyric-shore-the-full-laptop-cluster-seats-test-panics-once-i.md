+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# The full laptop cluster seats test panics once in lease_in

## Question

`a_full_laptop_leaves_the_cluster_seats_free` (`crates/relais/tests/programme_capacity.rs:806`) panicked once in `lease_in` (`:171`, `a fixed sizing with a free slot admits`) on the t56 rebase and passed on the next run of the same tree. A fixed sizing with a free slot should always admit: either the test reads shared host state, or the admission is racy.

## Look at

- `crates/relais/tests/programme_capacity.rs:157` (`lease_in`) and `:806`.
- What the test shares with other tests or the real host (load, slots, clock) that could make the slot read busy.
- t56 (#1396), which added cluster seats to capacity.

## Answer looks like

- The cause, shown by a forced run or a written account of what was tried.
- A fix that removes the race, not a retry.
- 50 runs in a row pass under load.
