+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["homelab", "relais-fabric"]
+++
# The homelab tick has an operator identity on the primary

## Question

The homelab tick writes its node heartbeat, its day spend and the shared kill
switch on the primary; those calls need an operator identity, not a task
principal. homelab an-t152 grants only task principals, and no ticket grants
the tick an operator identity. Give the homelab tick one (the identity, how it
reaches the tick's pod, and the primary's acceptance of it), so homey-quill and
icy-deer can switch the homelab node to `shared_state = "external"`. Settle it
before any node switches.

Filed by the fold of svelte-flock (its leftovers, 2026-12-26).

## Look at

- svelte-flock's Resolution; relais-fabric `crates/primary/src/lib.rs` (who may
  call the fleet-row, heartbeat, day-spend and switch calls).
- homelab an-t151 (the Mac's operator door) and an-t152 (task principals).

## Answer looks like

From the homelab tick's pod, an authenticated heartbeat, day-spend write and
switch read against the deployed primary succeed, and the same calls with a
task principal are refused.
