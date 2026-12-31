# Full reviews: Catch-up names a missing worktree

Round 1 (body 7ac59ae2daba):

- backend, approve-with-changes (35k, 32 s): 1 medium, the standing-worktree
  assertion must use the resolved path (macOS `/tmp`). Accepted.
- lang:rust, approve-with-changes (35k, 114 s): 1 medium, the same; 2 low, branch
  on `is_dir()`; 3 low, a locked worktree shows `locked`. Accepted.
- tui, approve-with-changes (34k, 45 s): 1 medium, say that the directory is gone.
  Accepted. 2 low, name `worktree prune` too. Rejected: the ticket names
  `worktree list`, and prune forgets every prunable worktree. 3 medium, the
  resolved path. Accepted.
- unix, approve-with-changes (40k, 38 s): 1 medium, the resolved path; 2 low,
  `locked`. Accepted.

Round 2 (body 401781f5c8c4):

- backend, lang:rust, approve-with-changes (31k, 37 s; 25k, 29 s): 1 high,
  `canonicalize` gives a verbatim path on Windows; use `rev-parse
  --show-toplevel`. Accepted.
- tui: approve (11k, 8 s).
- unix, approve-with-changes (14k, 16 s): 1 low, `is_dir()` is also false when the
  directory cannot be read. Carried into implementation.

Final body (b5db774b0c5e): codex (gpt-6-astra) approve, no findings; backend
approve (23k, 17 s).
