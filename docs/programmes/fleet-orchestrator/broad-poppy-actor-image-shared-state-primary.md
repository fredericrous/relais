+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = []
repos = ["homelab", "relais"]
+++
# The actor image reaches a shared-state primary

Moved from homelab-offload t48 on 2026-12-23, when that programme wound down. In this ticket a bare `tNN` other than its own id means a homelab-offload ticket (`../homelab-offload/`), not one of this map's.

## Question

t44 settled that an actor's spend reaches the laptop through the shared counter (`shared_state = "external"`), which needs a conforming primary and the closed client (an-t13) reachable from the actor. Decide and set up the actor image's machine settings so every settle an actor makes lands on the primary.

## Look at

- t44's Resolution (`t44-actor-usage-out-of-actor.md`), follow-up 1, and `docs/shared-state.md`.
- an-t13 and an-t48 (the image) in the homelab repository.

## Answer looks like

The image's machine settings and a measured actor run whose settle is read back by the laptop's `daily_spent`.

## Handoff

held: relais-fabric's primary has no spend counter (the client's `daily_spent` and `spent_between` answer `None`, `crates/client/src/lib.rs:238,243`), so a measured actor settle cannot be read back by the laptop. Needs first: the spend slice in relais-fabric (global counter, `spent_between`, cap), an-t152's agent grants, and `relais-private` (an-t138) in the actor image (an-t48 still installs public relais 0.104.0, no `shared_state = "external"`, no primary address). Setting `external` now would fail closed or read `None`. Retry once the spend slice lands.
