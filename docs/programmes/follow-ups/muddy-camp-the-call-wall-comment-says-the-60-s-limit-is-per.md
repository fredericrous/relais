+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the CALL_WALL comment says the 60 s limit is per git call

## Question


The `CALL_WALL` comment in `turn.rs` should say the script's 60 s limit applies to one git call; several slow calls can still pass 90 s. Filed by the fold of cedar-scroll (PR #1582). Source: its leftovers.
