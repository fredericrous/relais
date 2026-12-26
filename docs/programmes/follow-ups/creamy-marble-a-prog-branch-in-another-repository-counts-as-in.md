+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A prog/ branch in another repository counts as in flight for the frontier and the stranded pass

## Question

The frontier and the stranded pass read a ticket's `prog/` branch only in the map's own repository; a branch in another repository named by `repos` is not in flight to them (only the hold-review page names it). Read it, with a decision on which repository's branch wins. A test pins today's reading.

Filed by the fold of hollow-pillow (PR #1460). Source: its leftovers.
