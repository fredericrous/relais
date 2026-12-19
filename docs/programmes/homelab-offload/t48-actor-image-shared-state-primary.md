+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["homelab", "relais"]
+++
# The actor image reaches a shared-state primary

## Question

t44 settled that an actor's spend reaches the laptop through the shared counter (`shared_state = "external"`), which needs a conforming primary and the closed client (an-t13) reachable from the actor. Decide and set up the actor image's machine settings so every settle an actor makes lands on the primary.

## Look at

- t44's Resolution (`t44-actor-usage-out-of-actor.md`), follow-up 1, and `docs/shared-state.md`.
- an-t13 and an-t48 (the image) in the homelab repository.

## Answer looks like

The image's machine settings and a measured actor run whose settle is read back by the laptop's `daily_spent`.
