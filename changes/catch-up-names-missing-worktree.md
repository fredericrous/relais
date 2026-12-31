When a launch cannot move a ticket branch because the worktree holding it was
deleted but not pruned, the `greenlift: catch-up:` line now says that its
worktree's directory is gone and suggests `git -C <repo> worktree list`. For a
diverged branch it suggested `git status` in the missing directory, which cannot
run.
