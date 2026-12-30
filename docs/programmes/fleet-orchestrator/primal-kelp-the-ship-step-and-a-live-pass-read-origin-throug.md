+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# the ship step and a live pass read origin through the cancellable runner

## Question

Three reads still use the non-cancellable runner and wait out their time limits on a Ctrl-C: the ship step's `Forge::open` (`git remote get-url origin`, then the pull request read, `drive/ship.rs:216`), a live pass's `fetch origin`, and a live pass's `ls-remote origin`. Move them to the cancellable runner and test each with a signal (found by elated-stream, PR #1657).
