+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Two tickets carry the id f200

## Question

The id `f200` names two tickets. One is this map's
`f200-repo-worktree-budget`, closed on origin/main. The other is
`f200-rnd-ci-never-posts-push-gate`, held on the branch
`prog/follow-ups/f171-held-f200`. f200's Resolution asked for the second to
be renumbered. Nothing has renumbered it, and nothing refuses a duplicate id
when a map is checked.

Which ticket takes a new id, and should `relais programme check` refuse a
map where two ticket files share an id?

## Look at

- `git ls-tree` on `origin/prog/follow-ups/f171-held-f200` for the held
  ticket's file name.
- The checks `relais programme check` runs on a map's ticket files.
- f200's Resolution, the follow-up list.

## Answer looks like

`relais programme check` on a map with two files sharing an id exits non-zero
and names both files. The held ticket is renumbered, and its branch's file
name and front matter agree with the new id.
