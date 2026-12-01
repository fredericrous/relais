+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t04-adr-drive-is-the-only-mode"]
repos = ["skills"]
+++
# The worktree-task Handoff section ends in a drive

## Question

Boundary 3 and the programme steps of the Handoff section in `parts/workflow/skills/worktree-task/SKILL.md` end a ticket with a one-ticket `next:` line from `relais programme next --claim`. A ticket session started by a driver reports to it and ends; a driver ends with the drive line. Rewrite those steps.

## Look at

- `parts/workflow/skills/worktree-task/SKILL.md`, Handoff, "Steps" step 4, and the size boundary variant.
- t04's Resolution.

## Answer looks like

The skill carries no one-ticket `next:` rule. A skills release and the installed copy carry it. The size boundary keeps its own resume line, which names the ticket, because that session continues its own ticket.

## Resolution
