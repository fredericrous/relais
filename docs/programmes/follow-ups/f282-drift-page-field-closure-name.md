+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Rename the weak `field` closure in `drift_page`

## Question

Filed from [f209](f209-dirty-worktree-at-end-is-held.md)'s final answer (PR #1234). The `field` closure in `drift_page` (`notify.rs`) has a weak binding name that predates f209's change.

## Look at

- `crates/relais/src/cli/programme/notify.rs`, `drift_page`.

## Answer looks like

The closure renamed to say what it reads; behaviour and tests unchanged.
