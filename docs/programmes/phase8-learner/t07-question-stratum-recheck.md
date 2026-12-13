+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-11-29"
+++
# The question stratum's corrected rate a week after own answers began to count

## Question

On 2026-11-21 `main question d1-2 unknown` had 2 of 5 drawn strong outcomes
corrected (40%) against 7% undrawn; under label policy 2 (D34) it reads 12 drawn
(17%) and 94 undrawn (4%). A week later: what are its drawn and undrawn
counts and corrected shares, has the pooled stop rule fired, and does the
drawn arm's corrected share still exceed the undrawn arm's by more than the
15-point margin inside that stratum?

## Look at

- `set -o pipefail; relais report --since 2026-11-01 --no-import | awk '/^session routing \(/{p=1} /^learning:/{p=0} p'`
  (the exploration block; an empty block is a failed report, not zero
  rows), `router_exploration_stops`.

## Answer looks like

The stratum's two rows before and after, the stop rule's state, and one
sentence on whether exploration on main questions looks harmful at that
size; if the drawn share stays over the undrawn by 15 points at 20 drawn,
a ticket on ε for that stratum.

## Resolution

gist: main question d1-2 unknown reads drawn 14 (14%) vs undrawn 159 (5%) on 2026-12-13: a 9-point gap, under the 15-point margin; the stop rule has not fired.

Measured 2026-12-13 with `relais report --since 2026-11-01 --no-import`
(policy v2):

| stratum `main question d1-2 unknown` | drawn | undrawn |
|---|---|---|
| 2026-11-21, label policy 1 | 5 (40% corrected) | (7%) |
| 2026-11-21, label policy 2 (D34) | 12 (17%) | 94 (4%) |
| 2026-12-13 | 14 (14%, about 2 corrected) | 159 (5%, about 8 corrected) |

Stop rule: `router_exploration_stops` holds 0 rows, so the pooled rule has
never fired. The drawn arm is 14 of 20 drawn tasks, projected to reach 20 on
2027-01-07.

The drawn share is 9 points over the undrawn, inside the 15-point margin, and
at 14 drawn the interval is wide. Exploration on main questions does not look
harmful at this size: the 40% of 11-21 was a 5-task artefact of label policy 1.
No ticket on ε for this stratum: it did not stay over 15 points at 20 drawn
(not yet at 20; recheck only if the gap widens past 15 points then).
