+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# KilledInTheInstall points HOME at the temporary home

## Question

In `KilledInTheInstall` (`scripts/test_greenlift_cutover.py`, from [hazy-glider](hazy-glider-test-a-cutover-revert-after-a-kill-during-the-pl.md)), point `HOME` at the temporary home as well as `PATH`, so a command the test does not fake cannot act on the real `~/.claude`. A low review finding left unfixed on hazy-glider's last tree.

