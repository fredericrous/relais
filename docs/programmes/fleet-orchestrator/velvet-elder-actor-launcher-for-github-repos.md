+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = ["t58-drive-launches-into-the-cluster"]
repos = ["homelab", "relais"]
+++
# The actor launcher serves repositories hosted on GitHub

## Question

t55's launcher serves homelab only, and t59 widens it to any Forgejo
repository. relais, greengate, greenbelay and most programmes live on
GitHub, so with the laptop closed their tickets cannot start anywhere. Decide
and build the GitHub path for an actor: how it clones (t71), which bot
account and fork it pushes to, the narrowest token it holds, the egress
allowlist entries it needs, and how the tick ships the PR it reports.

## Look at

- t55's Resolution, t59, t71.
- homelab `scripts/substrate/ticket-launch/launch.sh`, agents-many-nodes
  an-t233 (the narrow GitHub bridge token) and an-lithe-statue/an-t274 (the actor
  bot's trust).

## Answer looks like

One relais ticket started in an actor by the tick, its PR opened from the
bot's fork and merged by the tick with `greengate ship`.
