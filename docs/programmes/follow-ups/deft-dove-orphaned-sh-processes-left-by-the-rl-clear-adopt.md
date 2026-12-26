+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Orphaned sh processes left by the rl-clear-adopt tests

## Question

Find which test leaves orphaned `sh` processes running from the `rl-clear-adopt-*` test directories (pids 58321, 58836, 61646 and 61863 seen on 2026-12-25), and make it kill its children on panic or timeout. Filed from the fold of genial-kite (#1407); same kind as nutty-moth (`yes` leaks).

## Look at

- `crates/relais/tests/programme_clear.rs`: `World::new("adopt")` makes the `rl-clear-adopt-*` directory (`rl-` is `SCRATCH_PREFIX`), and `kill_tree` stops the launchers but not the detached sessions.
- `ps -o pid,ppid,command` for the live orphans.

## Answer looks like

- The test named, its children reaped, and no `sh` left after a run under load.
