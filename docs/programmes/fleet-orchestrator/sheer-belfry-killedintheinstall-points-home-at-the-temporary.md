+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# KilledInTheInstall points HOME at the temporary home

## Question

In `KilledInTheInstall` (`scripts/test_greenlift_cutover.py`, from [hazy-glider](hazy-glider-test-a-cutover-revert-after-a-kill-during-the-pl.md)), point `HOME` at the temporary home as well as `PATH`, so a command the test does not fake cannot act on the real `~/.claude`. A low review finding left unfixed on hazy-glider's last tree.


## Resolution

gist: KilledInTheInstall patches HOME to the temporary home beside PATH, and `revert` asserts a child process sees it.

`scripts/test_greenlift_cutover.py`: `HOME` joins `PATH` in the `patch.dict`; `revert` runs `printenv HOME` through `mac.attempt` and expects the temporary home. Without the patch two tests fail; with it all 24 pass. Plan: docs/plans/2026-12-31-killedintheinstall-points-home.md.
