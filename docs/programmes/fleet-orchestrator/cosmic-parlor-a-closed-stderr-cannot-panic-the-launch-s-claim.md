+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# a closed stderr cannot panic the launch's claim hand-over or release

## Question


Filed from the leftovers of [cosmic-cart](cosmic-cart-ctrl-c-during-launch-catch-up-gives-no-hint.md) (greenlift PR #1784). A reviewer raised that the claim hand-over or release may reach an `eprintln!` in `crates/greenlift/src/shared_state/switch.rs` or `node.rs`; with stderr closed that panics before the release. It was not traced. Can any such call be reached, and if so, should it drop a closed-pipe error?

## Look at

- `eprintln!` calls in `crates/greenlift/src/shared_state/switch.rs` and `node.rs`.
- [arctic-cave](arctic-cave-reap-path-eprintln-calls-panic-on-a-closed-stder.md), the same question for the reap path.

## Answer looks like

Either a note that no such call is reachable, or a test that closes stderr during a launch's claim hand-over and release and sees the claim released, with no panic.

## Resolution

gist: a `programme launch` with a closed stderr no longer panics while it hands over or releases the ticket's claim

Yes, such calls were reachable, mostly outside the two files named. A bounced
ticket, a paused map, an unmet `waits_on` and a missing shared state each
printed with `eprintln!` before the driver's claim was released, so a closed
stderr ended the launch with 101 and the claim held. Those writes now drop the
error, and `clippy::print_stderr` is denied on them. The mirror warnings in
`switch.rs` are fixed the same way. `node.rs` needed no change: its one call is
in the registry pointer's `heal`, which a launch does not call. Six tests in
`crates/greenlift/tests/programme_launch.rs` close stderr; each fails with 101
on the old sources.

Lines a launch writes while its claim is only the driver's and no release
follows are not all covered: those in `launch.rs` were converted, those of
repository waits and clones, host place, load gate and disk floor elsewhere
were not.

Plan: `docs/plans/2026-12-31-launch-claim-survives-closed-stderr.md`.
