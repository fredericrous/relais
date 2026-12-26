+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# How long a real Ctrl-C takes to stop programme drive on a busy claim lock

## Question

Send a real Ctrl-C (SIGINT from a terminal) to `relais programme drive` while its claim waits on a busy claim lock, and measure how long it takes to exit 130. `drive` does not take the lock itself: it runs `programme claim` as a child with no cancel flag, so the child keeps waiting and `drive` exits only once the child ends. Is that wait acceptable in both cases: a stuck lock, and a lock whose claims keep changing? Filed from the fold of genial-kite (#1407), which did not test it with a real signal.

## Look at

- `crates/relais/src/cli/programme/drive.rs` (`run_within`: the claim runs with no cancel flag)
- `crates/greenlift-programme/src/programme/claim/store.rs` (`Store::lock`, `lock_within`)
- `crates/relais/tests/programme_drive.rs`: `a_sigterm_during_a_claim_waits_for_it_then_releases_it` already holds drive's claim child, signals drive, and checks that it waits; start from it with SIGINT and a busy lock (`a_sigint_during_the_pass_s_own_git_read_ends_the_tick_at_once` shows the SIGINT and the 130).

## Answer looks like

- The time to exit 130 in each case, from a test or a recorded run, and either a change that shortens it or a note that it is acceptable.
