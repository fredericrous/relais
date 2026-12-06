+++
type = "grilling"
mode = "hitl"
status = "open"
blocked_by = ["t01-root-session-states"]
+++
# What the orchestrator may do to a root session

## Question

For each root-session state t01 can read, what does the orchestrator do:
nothing, alert the person, submit a pending `next:` relay itself, resume the
session headless, or start a new session? A session with a terminal
attached may be one the person is typing in: may it ever be acted on? How
does this sit beside the clear-relay, so a relay is never submitted twice?

## Answer looks like

One action per state, with the condition that allows it and the guard that
stops a double action; recommendation first in each grilling round.
