+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Renumber the held ticket that carries the id f200

## Question

The id `f200` names two tickets. One is this map's
`f200-repo-worktree-budget`, closed on origin/main. The other is
`f200-rnd-ci-never-posts-push-gate`, held on the branch
`prog/follow-ups/f171-held-f200`. f200's Resolution asked for the second to
be renumbered. `relais programme check` already reports a duplicate id on
origin/main (f161), but it cannot see an id taken only on an unmerged branch.

Which new id does the held ticket take, and is the held branch's ticket
file renamed to match?

## Look at

- `git ls-tree` on `origin/prog/follow-ups/f171-held-f200` for the held
  ticket's file name.
- f161's Resolution, for the check that reports a duplicate id on main.
- f200's Resolution, the follow-up list.

## Answer looks like

The held ticket carries a free id, and its branch's file name and front
matter agree with it. `relais programme check` on origin/main, with that
branch merged, exits 0.
