+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the catch-up's failure line for a deleted, unpruned worktree says its directory is gone and suggests `git -C <repo> worktree list`

In `set_aside`, a holder whose directory is gone now ends the line with
`its worktree's directory is gone; next: git -C <repo> worktree list`, in place of git's
spawn error and a `status` in the missing directory. A standing worktree keeps
`git -C <worktree> status`. The gone-directory test asserts the line and fails
without the change.
Plan: `docs/plans/2026-12-31-catch-up-names-missing-worktree.md`.
