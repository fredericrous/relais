+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Folds append to the map instead of replacing its shared sections

## Question

Filed 2026-12-26 by the person (high priority), from a review of the
multi-agent design-pattern article (MachineLearningMastery, 2026-12-24). Its
symptom table: "agents duplicate work in a shared workspace" comes from "no
clear ownership rules"; the fix is to "assign clear ownership of each task or
resource". A drive is a fan-out whose combine step is the fold, and the map is
the shared workspace every fold writes.

Measured 2026-12-26 in `~/.local/state/relais/orchestrator/events.jsonl`:
`map_merge` was `refused` 4,338 times, `merged` 785 and `text` 457. These are
events, retries included, not distinct conflicts. The refusal reasons:

| Reason | Events |
|---|---|
| both sides replaced the handoff | 2,070 |
| section Not yet specified changed on both sides | 1,711 |
| a handoff entry changed on both sides (an-t189, t33/t36) | 155 |
| section Out of scope changed on both sides | 85 |
| handoff entries added at one place of an oldest-first log | 66 |

The merge driver (plan `2026-12-18-programme-map-merge-driver`) already
merges `## Decisions so far` and `## Handoff` entry by entry. It refuses by
design when a side rewrites the whole Handoff and when two sides touch
`## Not yet specified` or `## Out of scope`. So the cause is how a fold writes
the map, not the driver: each fold rewrites shared sections instead of adding
its own entry.

Make a fold own only what it adds, as `relais programme show` already does for
Decisions (a ticket writes only its ticket file):

1. **Handoff:** the fold brief and the event model run add one dated entry and
   never replace earlier ones. A drained map's closing Handoff is one new entry
   too. Decide whether the "current state" paragraph moves to a generated
   view (`show`) so nobody has to rewrite it.
2. **Not yet specified and Out of scope:** make them entry-keyed (one bullet
   per entry with a stable key), so the driver can merge them like Decisions;
   or let a fold record the fog it clears in its ticket's Resolution and build
   the section on read.
3. Recount the `map_merge` refusals by reason over a week after the release,
   against the table above.

## Look at

- `relais programme merge-map` and its refusal reasons.
- The `Done` fold brief and the event model run's brief (the drive code,
  `EventKind::Done`), and the "Who writes the map" section of
  `claude-plugin/skills/programme/SKILL.md`.
- The 2026-12-26 refusals with the highest counts per map
  (`jq 'select(.kind=="map_merge" and .result=="refused") | .path'`).

## Answer looks like

A merged relais PR in which a fold adds entries and never replaces a shared
section, a test where two sibling folds on one map merge with no refusal, and a
recount filed as a dated ticket (`due` one week after the release).
