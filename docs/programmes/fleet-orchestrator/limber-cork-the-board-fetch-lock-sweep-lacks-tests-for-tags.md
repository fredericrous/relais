+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the board-fetch lock sweep lacks tests for tags, packed-refs, deadlines and worktrees

## Question


The board-fetch lock sweep has no test for: `refs/tags` locks, `packed-refs.lock` and `packed-refs.new`, a non-zero git exit that leaves a fresh lock, a linked worktree, or its 5 s deadlines. Source: leftover of spicy-jar (greenlift PR #1887).

## Look at
- greenlift `crates/greenlift/src/cli/programme/stranded/repository.rs`: the sweep and its deadlines.
- The `programme_stranded` tests added by PR #1887.

## Answer looks like
One test per listed case, each failing when the sweep is stubbed out. A test shows that each search and removal phase stops starting filesystem calls after 5 s.

Added by the fold of dusty-saddle (greenlift PR #1924): PR #1924 also checks the search deadline before each directory, and prints a "could not look for ref locks" warning with a hint (`if the next fetch fails with "cannot lock ref", remove the .lock file it names …`) whatever `--quiet` says. No test covers the per-directory deadline check, or that warning and its hint; add one for each.
