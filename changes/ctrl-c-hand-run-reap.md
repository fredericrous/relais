A Ctrl-C (or SIGTERM) during `greenlift programme reap` run by hand now ends
its `git fetch origin` and exits 130 or 143, keeping the worktrees not yet
judged as deferred. A removal under way is finished first, and the reap says so at once. Before, the reap died
at once and left that `git` running. A repeat of the same signal still
kills at once, unless a `git` is still being ended.
