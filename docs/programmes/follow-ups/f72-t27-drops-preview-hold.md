+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# fleet-orchestrator t27 drops the preview hold on rebase

## Question

#750 (ADR-0098) removed "or when a UI change has no `evidence:` preview" from
the Held list in the Drive section of `claude-plugin/skills/programme/SKILL.md`.
The held branch `prog/fleet-orchestrator/t27-tick-drives-programmes` rewrites
that file and still has the old sentence. When t27 rebases, does its version
keep the removal, with the line saying that a UI ticket ships with its PR
evidence (ADR-0098)?

## Look at

- `claude-plugin/skills/programme/SKILL.md`, Drive section, Held list
- `docs/programmes/fleet-orchestrator/t27-tick-drives-programmes.md`
- decisions `docs/adr/0098-a-programmes-approval-covers-its-tickets-previews.md`

## Answer looks like

t27's merged SKILL.md has no preview hold (`grep -n "evidence:\` preview"`
finds nothing in the held list). Close this ticket with that line.

## Resolution

gist: t27 merged (#755, 8a791be2c) keeping ADR-0098's removal; no preview hold.

t27 landed through #755 on 2026-12-08, after #750. On origin/main,
`grep -n "evidence:\` preview" claude-plugin/skills/programme/SKILL.md`
finds nothing, and the Held list of the Drive section ends with "A UI
ticket is not held for a preview: the person's approval of the programme
covers it, and it ships with the guide and screenshots in its pull request
(ADR-0098)." No change needed.
