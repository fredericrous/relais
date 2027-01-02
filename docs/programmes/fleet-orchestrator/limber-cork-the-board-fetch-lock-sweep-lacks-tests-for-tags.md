+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution
gist: each case of the board fetch's lock sweep has a test that a stubbed or
broken sweep turns red.

`clear_fetch_locks` takes the clock its two 5 s walls read; production passes
`Instant::now`, and no behaviour changed. The tests cover `refs/tags` locks,
`packed-refs.lock` and `packed-refs.new`, a non-zero git exit (not swept, with
a killed run as the control), a linked worktree, a deadline at a directory, at
an entry and at a removal, an unreadable ref directory, a symlinked one, and
the warning and hint when the git directory cannot be read under `--quiet`.
Plan: `docs/plans/2027-01-01-lock-sweep-cases-tested.md`.
