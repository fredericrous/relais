+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A fresh headless session is not refused by relais onboarding

## Question

agents-many-nodes an-t05's laptop pre-check (2026-12-05) found that relais
onboarding refuses a fresh `claude -p` session until trust exists, so a
session the orchestrator starts in a new container cannot run relais. It
names this a relais follow-up with no ticket. How does a headless session
get trust before it starts (inherited from a primary, baked into the image,
granted by the launcher), and what does relais change?

## Look at

- homelab `docs/programmes/agents-many-nodes/` an-t05 (its pre-check table)
  and an-t33.
- relais onboarding and `relais trust` (`crates/relais/src/`, `mcp__relais__onboard`).

## Answer looks like

A merged change, or the chosen trust path recorded with its ticket, and a
headless `claude -p` in a scratch config dir that runs one relais inspect
without a refusal.
