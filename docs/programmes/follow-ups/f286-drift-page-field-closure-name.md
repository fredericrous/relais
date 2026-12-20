+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Rename the `field` closure in `drift_page`

## Question

Filed from [f209](f209-dirty-worktree-at-end-is-held.md)'s final answer (PR #1234). In `drift_page` (`notify.rs`), the closure bound as `field` has a weak name that says nothing about what it reads. The name predates f209.

## Look at

- `drift_page` in `crates/greenlift-programme/src/programme/notify.rs`.

## Answer looks like

The closure carries a name that says what it extracts; behaviour unchanged, the `notify` tests pass.
