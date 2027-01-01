+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: `programme launch`, `relaunch`, `claim`, `release` and `wait` with a closed stderr exit as they do with it open, and leave the claim the same

Yes, the lines were reachable while a claim is held: repository waits and
clones, host place, the load gate, the `claim`, `release` and `wait` commands,
`relaunch`, and `exit_status`, which `wait` runs before it releases a leftover
claim. They now print through `ctx::say`, with `clippy::print_stderr` denied on
those modules and on `resolve_ticket_id`. Seven new closed-stderr tests in
`crates/greenlift/tests/programme_launch.rs` fail with 101 on the old sources.

The `disk_floor.rs` lines that still use `eprintln!` are not reachable while a
claim is held (they are in `tick`, which runs before a pass claims);
[bright-fiord](bright-fiord-programme-crate-eprintln-calls-left-panic-on-a-c.md)
owns them. `greenlift wait run` holds no programme claim.

Plan: [claim-holding commands survive a closed stderr](../../plans/2027-01-01-launch-lines-survive-closed-stderr.md).
