+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# turn::leave returns Result, narrow turn visibility, one Branch::pr_number

## Question


In the stranded pass, make `turn::leave` return `Result<(), Unread>`, narrow `turn` visibility to `pub(super)`, and add one `Branch::pr_number()`. Filed by the fold of cedar-scroll (PR #1582). Source: its leftovers.
