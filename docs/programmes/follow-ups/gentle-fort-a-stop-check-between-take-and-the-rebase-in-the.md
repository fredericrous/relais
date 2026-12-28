+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a stop check between take and the rebase in the stranded pass

## Question


Add a stop check between `take` and the rebase, so Ctrl-C keeps the PR in flight without starting a land. Filed by the fold of cedar-scroll (PR #1582). Source: its leftovers.
