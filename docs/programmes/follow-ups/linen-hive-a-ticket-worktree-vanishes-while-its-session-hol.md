+++
type = "research"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A ticket worktree vanishes while its session holds the claim

## Question

During greenrack's follow-ups ticket f569 (greenrack#446), the ticket worktree `greenrack-wt-f569` disappeared while the session still held the claim and was running. This happened on 2026-12-23, between about 10:30 and 11:50 UTC. The branch survived and the tree had no uncommitted changes. What removed it? A worktree sweep, a fold-time reap or an idle guard are the suspects. The session searched local state and logs and found nothing that named the cause. Does any relais or sweep path remove a worktree whose ticket claim is live, and if so, what stops it?

## Look at

- The fold-time reap (f108), the sweep idle guard (f107) and the worktree disk budget (f200): which of them can remove a `*-wt-<ticket>` worktree, and whether each one checks for a live claim first.
- The `worktree-sweep` skill and any scheduled sweep that ran on this host on 2026-12-23.
- relais logs and state for greenrack around that window.

## Answer looks like

The path that removed the worktree, named with the log line or code that shows it, and a guard against removing a worktree while its claim is live. If the cause cannot be found, list what was ruled out and add a log line that names the remover the next time.
