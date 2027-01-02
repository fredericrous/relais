+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# try_say is must_use so a once-only mark cannot drop its answer

## Question

Filed from the leftovers of [linen-brick](linen-brick-a-once-only-stderr-line-lost-to-a-closed-stderr.md) (greenlift PR #1945, merged as db06462616); low Rust review finding, not applied. Add `#[must_use]` to `try_say` in `crates/greenlift/src/cli/ctx.rs`, so a later caller cannot drop the answer a once-only mark depends on. Fix any call site the lint then flags.

## Look at

- `try_say` in `crates/greenlift/src/cli/ctx.rs` and its callers.

## Answer looks like

`try_say` carries `#[must_use]`, clippy passes, and no caller drops its result.
