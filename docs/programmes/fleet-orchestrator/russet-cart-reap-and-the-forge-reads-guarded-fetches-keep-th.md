+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# reap and the forge reads' guarded fetches keep the SIGKILL paths

## Question


The guarded fetches in `reap` and in the forge reads have the same SIGKILL paths as the board fetch and can leave a ref lock. Source: leftover of spicy-jar (greenlift PR #1887), which named them as a follow-up.

## Look at
- greenlift `reap` and the forge-read fetch sites, and `features/stop-a-running-command.md`.
- The board fetch fix of PR #1887, for the pattern.

## Answer looks like
Each guarded fetch in `reap` and the forge reads either stops with SIGTERM before any SIGKILL and clears the locks it left, or a test shows that no lock is left on each path.
