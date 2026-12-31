+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Scenarios for 14 unmapped programme keys

## Question

decisions f493 regenerated greencrag's P6 surface list at relais `f51297b7c8`. No
feature at that pin owns 14 of the keys, so each one carries `| unmapped:…`:
`find-session`, `wait run`, and the `programme` keys `merge-map`, `next-id`, `bump`,
`unbump`, `bumps`, `relaunch`, `follow`, `close-pane`, `replay`, `reclaim`,
`stranded` and `repos clone`. Each key needs a Scenario in the feature that owns it,
under its current name (`greenlift` since `022f7463ec`).

## Look at

- decisions `docs/programmes/follow-ups/f493-greencrag-surface-list-drift-unmapped.md`: its Resolution.
- greencrag `docs/plans/2026-12-05-greencrag-build-plan.p6-surfaces.txt`: the `| unmapped:` lines.
- relais `features/`: the feature files that own the neighbouring keys.

## Answer looks like

Each of the 14 keys has a Scenario. `greencrag check` on relais at the new commit
reports none of them as unmapped. The Resolution names the commit, and the follow-on
change in greencrag drops their `| unmapped:` labels (decisions wiry-cuckoo regenerates
that list).
