+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais", "homelab"]
+++
# A relais run's grant survives adding `origin` in an actor

## Question

relais keys a run's permission on the repository's `origin` URL. In an Agent Substrate actor the seed repository had no `origin`, so the grant baked into the image was lost once `origin` was added (an-t42), and no relais run happened there. Either bake the grant with `origin` set, or key it so that adding `origin` keeps it.

## Look at

- t02's Resolution (`t02-remote-launcher.md`), follow-up 1.
- an-t41 and an-t42 in the homelab repository (`docs/programmes/agents-many-nodes/`).

## Answer looks like

The chosen keying, with a test that adds `origin` after the grant and still runs, and the an-t48 image change if the grant is baked instead.
