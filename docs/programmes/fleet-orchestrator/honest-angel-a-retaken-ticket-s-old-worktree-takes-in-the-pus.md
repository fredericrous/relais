+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a retaken ticket's old worktree takes in the pushed commits

## Question

From rural-nectar (greenlift PR #1685), filed by its fold.
A node that takes a ticket back, after a peer took it over and pushed, may still
hold its own old worktree or local branch of that ticket. The programme skill
tells the new session to continue in that worktree, and nothing brings in the
commits the peer pushed first, so the session builds on a stale base.

## Look at

- rural-nectar's Resolution and plan `docs/plans/2026-12-30-takeover-from-a-pushed-branch.md`.
- Where the launch picks an existing ticket worktree, and the programme skill's resume wording.

## Answer looks like

A ticket retaken on a node with an old worktree starts from the pushed branch's
tip (fast-forwarded, or the stale worktree set aside when it holds unpushed work),
with a test that fails without the change.
