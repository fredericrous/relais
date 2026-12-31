When a launch cannot set a ticket branch aside because the worktree holding it
was deleted but not pruned, the `greenlift: catch-up:` line now says that its
directory is gone and suggests `git -C <repo> worktree list`. It suggested
`git status` in the missing directory, which cannot run.
