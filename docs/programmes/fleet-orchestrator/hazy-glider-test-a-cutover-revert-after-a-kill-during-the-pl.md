+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# test a cutover revert after a kill during the plugin install

## Question


Add a test to the cutover job's suite (`scripts/greenlift-cutover.py`, merged in PR #1731) for a revert after the job is killed during the plugin install (step 7). The revert must leave 0.125.0 able to read its state and lift only the job's own stop. Filed from the leftovers of salty-harbor.
