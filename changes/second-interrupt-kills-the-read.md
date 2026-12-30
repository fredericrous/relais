A second Ctrl-C within the one-second grace of a cancelled git read now kills
that git at once instead of ending the pass before the SIGKILL, so a `git` that
ignores SIGTERM no longer outlives the drive.
