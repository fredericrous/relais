+++
type = "research"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais", "agent-console", "homelab"]
+++
# How the orchestrator reaches the person

## Question

When a session waits on the person, is held, or keeps dying, how is the
person told, away from the terminal included: a macOS notification, a push
to the phone (ntfy or similar on the homelab), the agent-console cockpit, a
digest? What exists on this host and in the homelab today, and how many
alerts a day would the states of t01 produce?

## Look at

- `agent-console/README.md` (the fleet cockpit) and what it reads.
- The homelab for a notification service already deployed
  (`homelab/` manifests: ntfy, gotify, Alertmanager receivers).
- `<relais state>/watch/actions.log` and the clear-relay log for a day's
  volume of events.

## Answer looks like

The channel recommended, with what exists and what must be built, and a
noise budget: which events alert at once, which go to a digest.
