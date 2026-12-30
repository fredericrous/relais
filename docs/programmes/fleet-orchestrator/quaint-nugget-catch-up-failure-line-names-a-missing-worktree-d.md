+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# catch-up failure line names a missing worktree dir

## Question

From honest-angel (PR #1733), filed by its fold: an implementation-review
(backend) finding left unfixed. When a diverged ticket branch's worktree
directory has been deleted but not pruned, the launch catch-up's failure line
suggests `git -C <missing dir> status`, which cannot run. It should suggest
`git -C <repo> worktree list` instead.

## Look at

- `crates/greenlift-programme/src/programme/launch/catch_up.rs`, `set_aside`.
- honest-angel's Resolution and plan `docs/plans/2026-12-30-retaken-ticket-takes-in-pushed-commits.md`.

## Answer looks like

The failure line for a gone (unpruned) worktree names a command that runs from
the repository, with a test that fails without the change.
