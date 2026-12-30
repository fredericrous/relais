+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a logout during the cutover drain resumes the job, not failed

## Question


A logout that kills a command during the cutover drain ends the job as `failed` instead of resuming it. Nothing is changed when this happens. Make the job resume the drain (or record why it cannot) and test it in the scratch-`HOME` harness. Filed from the leftovers of salty-harbor (PR #1731).
