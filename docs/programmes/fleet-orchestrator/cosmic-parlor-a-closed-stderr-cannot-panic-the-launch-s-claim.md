+++
type = "task"
mode = "afk"
status = "open"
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
