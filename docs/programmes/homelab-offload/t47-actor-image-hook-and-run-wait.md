+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["homelab", "relais"]
+++
# The actor image enforces worker spawns and the brief waits outside the model

## Question

Two gaps in the actor path (an-t41). A relais PreToolUse hook in the actor image, so worker spawns are enforced, not only recorded. And the launch brief waits on a run's end outside the model, since `mcp__relais__run` returns at once and a `-p` session does not wait, instead of polling in the prompt.

## Look at

- t02's Resolution (`t02-remote-launcher.md`), follow-up 7 and 8.
- an-t41 and an-t48 (the image) in the homelab repository.

## Answer looks like

The hook in the image and a run showing a refused spawn; the wait moved out of the prompt, shown by a run that ends `accepted` with the session kept alive.
