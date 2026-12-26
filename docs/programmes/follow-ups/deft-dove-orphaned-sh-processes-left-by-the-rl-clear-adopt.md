+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Orphaned sh processes left by the rl-clear-adopt tests

## Question

Find which exit path of `a_driver_clears_with_three_running_and_the_next_one_adopts_them` leaves orphaned `sh` processes running from the `rl-clear-adopt-*` test directories (pids 58321, 58836, 61646 and 61863 seen on 2026-12-25), and make the test kill its children on panic or timeout. Filed from the fold of genial-kite (#1407). First check that the orphans are the test's: its fake session's gate loop is bounded, so a long-lived `sh` may be the detaching shell.

## Look at

- `crates/relais/tests/programme_clear.rs`: `World::new("adopt")` makes the `rl-clear-adopt-*` directory (`rl-` is `SCRATCH_PREFIX`), and `kill_tree` stops the launchers but not the detached sessions.
- `ps -o pid,ppid,command` for the live orphans.

## Answer looks like

- The leaking exit path named, its children reaped, and no `sh` left after a run under load.
