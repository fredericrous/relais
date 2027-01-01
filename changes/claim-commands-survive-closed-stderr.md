`greenlift programme launch`, `relaunch`, `claim`, `release` and `wait` with a closed
stderr no longer panic: each leaves the claim where it would be with stderr open, and
exits with the same code. Only the stderr lines are lost.
