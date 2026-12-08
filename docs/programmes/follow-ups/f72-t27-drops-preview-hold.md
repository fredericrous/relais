+++
type = "task"
mode = "afk"
status = "open"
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
