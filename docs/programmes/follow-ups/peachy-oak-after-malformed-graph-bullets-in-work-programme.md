+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["f218-graph-readability"]
repos = ["relais"]
+++
# after-malformed graph bullets in work-programme-tickets

Filed by the fold of fleet-orchestrator's sylvan-wheel (PR #1343), from that session's leftovers.

## Question

`greencrag check` gives five `after-malformed` warnings on
`features/work-programme-tickets.md` (lines 370 to 374): five graph bullets sit inside the
`After, per Scenario` list, where only per-Scenario outcomes belong. Move
them to `## Rules` of the same feature, so the check gives no warning on
that file.

f218's branch edits the same lines, so wait for it to merge, then rebase
on it.

## Look at

- `features/work-programme-tickets.md`, its `After, per Scenario` list.
- `greencrag check` output (the five `after-malformed` warnings).
- f218 (`f218-graph-readability.md`) for what it changes there.

## Answer looks like

The three bullets are Rules of the feature, and `greencrag check` exits 0
with no `after-malformed` warning on `features/work-programme-tickets.md`.

## Resolution
