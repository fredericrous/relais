+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the launch catch-up's fetch keeps the SIGKILL paths and clears no ref lock

## Question

The launch's catch-up fetch (`launch/catch_up.rs`) has the same SIGKILL paths the board fetch had, and it does not clear the ref locks a killed fetch leaves. Source: leftover of russet-cart (greenlift PR #1928), which covered `reap`, the lossless reap and `stranded`'s base fetch but not this one.

## Look at
- greenlift-programme `crates/greenlift-programme/src/programme/launch/catch_up.rs`, and `catch_up_branches` in `crates/greenlift/src/cli/programme/launch.rs`.
- `crates/greenlift-programme/src/programme/reap/fetch.rs` (`fetch_process` and its sweep) and `fetch_locks.rs`, the pattern to follow.
- cosmic-cart's note on a Ctrl-C during the launch catch-up.

## Answer looks like
The catch-up fetch either goes through `Runner::fetch` and clears the ref locks it left, or stops with SIGTERM before any SIGKILL and a test shows that no lock is left on its SIGKILL path. The sweep keeps the age rule and the symlink refusal of the other fetches.
