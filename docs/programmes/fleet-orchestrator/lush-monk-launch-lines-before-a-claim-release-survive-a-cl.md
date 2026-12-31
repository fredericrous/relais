+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# launch lines before a claim release survive a closed stderr

## Question

Filed from the leftovers of [cosmic-parlor](cosmic-parlor-a-closed-stderr-cannot-panic-the-launch-s-claim.md) (greenlift PR #1836). cosmic-parlor made the lines `launch.rs` writes before the driver's claim is released drop a closed-stderr error. Lines written while only the driver holds the claim are still `eprintln!` elsewhere: in `repos.rs` (repository waits and clones), `host_place.rs`, `capacity.rs` (load gate) and `disk_floor.rs`, and in the `claim`, `release` and `wait` commands. With stderr closed, any of them panics with 101 and leaves the claim held. Can each be reached before a release, and if so, does it drop the error the way cosmic-parlor's lines do?

## Look at

- `eprintln!` calls in `crates/greenlift/src/` `repos.rs`, `host_place.rs`, `capacity.rs`, `disk_floor.rs` and the `claim`, `release`, `wait` command sources.
- The closed-stderr tests in `crates/greenlift/tests/programme_launch.rs` and the `clippy::print_stderr` denies cosmic-parlor added.
- [handy-kernel](handy-kernel-one-closed-stderr-safe-say-helper-in-greenlift-p.md), a shared closed-stderr-safe `say` helper.

## Answer looks like

Each reachable line drops its write error and is under a `print_stderr` deny, with a test that closes stderr and sees the claim released and the usual exit code; or a note that a line is not reachable before a release.
