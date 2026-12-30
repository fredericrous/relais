+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2027-01-07"
+++
# Recheck the question stratum at 20 drawn

## Question

[t07](t07-question-stratum-recheck.md) read `main question d1-2 unknown` on
2026-12-13: 14 drawn (14% corrected) against 159 undrawn (5%), a 9-point gap
inside the 15-point margin. It projected the drawn arm to reach 20 on
2027-01-07 and asked for a recheck then (D36's watch item). At 20 drawn or
more: what are the two arms' counts and corrected shares, has the pooled stop
rule fired, and is the drawn share still more than 15 points over the
undrawn?

## Look at

- `set -o pipefail; relais report --since 2026-11-01 --no-import | awk '/^session routing \(/{p=1} /^learning:/{p=0} p'`
  (the exploration block; an empty block is a failed report, not zero rows),
  `router_exploration_stops`.
- t07's Resolution, for the earlier rows.

## Answer looks like

The stratum's row next to t07's, the stop rule's state, and one sentence on
whether exploration on main questions looks harmful at 20 drawn. A ticket on
ε for that stratum only if the gap is over 15 points. Below 20 drawn on the
due date: say so and re-date.
