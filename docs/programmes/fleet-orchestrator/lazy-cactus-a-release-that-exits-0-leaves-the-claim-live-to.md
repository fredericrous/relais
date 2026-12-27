+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A release that exits 0 leaves the claim live to the sweep

## Question

`relais programme release` exited 0 for alpine-ridge's session
(ticket alpine-ridge, session 58f90bd7), yet the claim still read as live to
the worktree sweep and to `worktree finish`. Both refused the worktree
`relais-wt-alpine-ridge` for that reason, so the worktree stays. Find why a
release that exits 0 leaves the claim readable as live, and make release
clear it for every reader. Then remove the stuck worktree
`relais-wt-alpine-ridge` once its claim reads released (never `--force`).

## Look at

- The `release` path of `programme claim` / release in the relais crate,
  and the reader the sweep and `worktree finish` use for "live".
- The claim record for alpine-ridge under the programme's state directory.

## Answer looks like

A test that releases a claim, exits 0, and then reads the claim as released
through the sweep and `worktree finish`, failing before the fix. The stuck
worktree is removed through `worktree finish` or the sweep, with a clean tree.
