+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# parse_worktrees cuts a worktree path holding a line feed

## Question

Filed from the leftovers of [plucky-jar](plucky-jar-reap-path-prints-escape-control-characters.md) (greenlift PR #1905, merged as 7057a1be4e). `parse_worktrees` reads `git worktree list --porcelain` line by line without `-z`, so a worktree path holding a line feed is cut before it reaches any message, and the reap and give-back print the cut path. Read from the code, not reproduced. Read the listing with `-z` (NUL-separated records) so a path with a line feed survives whole, and test it with a worktree whose path holds a line feed.

## Look at

- `parse_worktrees` in the greenlift-programme crate, and its callers in `reap.rs` and `reap/give_back.rs`.
- `git worktree list --porcelain -z` in git's documentation.

## Answer looks like

`parse_worktrees` reads the listing with `-z`, and a test over a worktree whose path holds `\n` gets the whole path back and its reap report line names that path, escaped.
