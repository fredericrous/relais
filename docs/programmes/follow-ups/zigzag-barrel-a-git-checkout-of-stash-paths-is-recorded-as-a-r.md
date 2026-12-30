+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A git checkout of stash paths is recorded as a revert

## Question


`git checkout stash@{n} -- <paths>` puts stashed work back, yet is
recorded as a revert. Found by t17: 2 of the 6 revert rows naming files
the task never recorded. Decide whether it is a revert, and stop
recording it as one if not.

## Answer looks like

The command shapes treated as reverts, with this one excluded or kept
and why.
