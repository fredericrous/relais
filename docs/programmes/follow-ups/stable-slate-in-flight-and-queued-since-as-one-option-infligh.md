+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# in_flight and queued_since as one Option<InFlight>

## Question


In the stranded pass, hold `in_flight` and `queued_since` in `stranded.json` as one `Option<InFlight>`. The persisted two-key form must stay readable. Medium, lang:rust. Filed by the fold of cedar-scroll (PR #1582). Source: its leftovers.
