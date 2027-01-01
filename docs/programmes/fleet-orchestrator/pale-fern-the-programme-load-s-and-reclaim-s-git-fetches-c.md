+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the programme load's and reclaim's git fetches can leave ref locks on SIGKILL

## Question

The programme load's fetch (`load/fetch.rs`, killed 2 s after SIGTERM) and `reclaim`'s `quiet_git` fetch (killed at once) can leave ref locks after a signal, since neither goes through `Runner::fetch`. Source: leftover of russet-cart (greenlift PR #1928).

## Look at
- greenlift-programme `crates/greenlift-programme/src/programme/load/fetch.rs` (about lines 128 to 131) and the `quiet_git` fetch of `reclaim`.
- `crates/greenlift-programme/src/programme/reap/fetch.rs`, the pattern russet-cart used.
- `features/stop-a-running-command.md`.

## Answer looks like
Each of the two fetches either goes through `Runner::fetch` and clears the ref locks it left, or a test shows that no lock is left on its SIGKILL path.
