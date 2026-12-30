+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# check a real kill during step 7 leaves no greenlift install child running

## Question

On macOS, check whether a real kill of the cutover job during step 7 leaves the `greenlift install` child running and writing settings or plugins while the restarted job reverts. The job's launchd settings let children outlive it (`AbandonProcessGroup`), and [hazy-glider](hazy-glider-test-a-cutover-revert-after-a-kill-during-the-pl.md)'s test kills only after the install has exited, so it cannot show this case. Report what runs and what the revert finds.

