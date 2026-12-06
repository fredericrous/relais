---
status: in-progress
branch: prog/agents-many-nodes/an-t44-push-size-handoff-to-move
repos: [relais]
ticket: homelab:agents-many-nodes/an-t44-push-size-handoff-to-move
---
# Push the size handoff of a programme ticket

## Change

- The programme skill's ticket protocol: a size handoff is always pushed to `origin prog/<slug>/<id>` (no PR). Always, not only when the next node differs: a session cannot know the next node.
- `frontier`/`launch`/`watch` need no change: `load.rs` already counts `origin` remote-tracking `prog/` branches, and a relaunch continues from the branch.
- worktree-task's "Leave it unpushed" (size boundary step 4) lives in the skills repository, outside this ticket's repos: filed as a follow-up.

## Verification

`relais programme check` (exit 0). The size-handoff paragraph read against `load.rs` `branch_tips` (reads `refs/remotes/origin/prog/<slug>/`): a pushed branch is seen by `frontier`. Step 1 now covers a node with no local worktree.
