+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# merge_turn leave says not in line on main after a merged PR

## Question


After greenlift PR #1887 merged (merge commit 71950f80b5, judged head 1a2330878e), `merge_turn.py leave` reported "not in line on main". The merge itself reads MERGED at the judged head. Find why `leave` reads the merge as not in line, and fix it or record why the report is harmless. Source: leftover of spicy-jar.

## Look at
- relais `merge_turn.py` `leave` and its in-line check.
- The turn state of greenharness/greenlift PR #1887.

## Answer looks like
A `merge_turn.py leave` after a merge reports in line, with a test; or the Resolution names the cause and why the report is harmless.
