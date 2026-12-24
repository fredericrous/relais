+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# reap --all exit code has no test for a failed listing

## Question

Filed from [bare-farm](bare-farm-pass-survives-removed-worktree.md)'s
Resolution. `reap --all` should exit 1 when a whole repository's listing
fails, or when a checkout is skipped because too many files are open. No
test covers either case. Add one for each, through `list_maps`, so a
regression that turns either into a silent success is caught.

## Look at

- `crates/relais/src/cli/programme/reap.rs`: `list_maps`, and the exit code
  that `reap --all` returns when a listing fails or a checkout is skipped.
- `crates/relais/tests/programme_repos.rs`: the fake `git` runner that
  bare-farm added, as the fixture to extend.

## Answer looks like

A test for each case that fails when `reap --all` exits 0 on a failed
listing or on a skipped checkout, and passes with the current exit code 1.
