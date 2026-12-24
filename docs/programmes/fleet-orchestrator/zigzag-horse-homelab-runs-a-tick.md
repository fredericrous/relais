+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = ["lanky-bay-two-ticks-share-one-fleet", "t58-drive-launches-into-the-cluster", "svelte-flock-the-primary-holds-the-fleet-s-shared-rows", "homey-quill-each-tick-claims-a-ticket-on-the-primary-before", "jade-grouse-a-lapsed-lease-is-taken-over-and-the-old-session", "steep-quail-an-ended-session-is-folded-once-by-either-tick", "icy-deer-one-kill-switch-and-one-spend-ceiling-for-both-t"]
repos = ["homelab", "relais"]
+++
# The homelab runs a relais tick that drives programmes with the laptop closed

## Question

Deploy the homelab's `relais-tick-loop` as lanky-bay decides: where it runs (a
Deployment in the `relais` namespace, one replica), the credentials it holds
(the CLIProxyAPI access key for its per-event `claude -p`, git credentials for
GitHub and Forgejo, the actor launcher's kubeconfig), where its state lives
(the shared store lanky-bay picks, not a pod's disk), and how it is updated when
relais releases.

## Look at

- lanky-bay's Resolution, t58 (the tick launches into the cluster), t71
  (repositories cloned on demand).
- homelab `scripts/substrate/ticket-launch/`, `apps/kubeopencode/` (egress
  templates), the `cliproxy` namespace.
- homelab-offload t05 (the `relais` namespace quota) and t09 (the floor).

## Answer looks like

The tick running on the homelab, and one measured night with the laptop
closed: a ready ticket of an approved programme started in an actor, its
`DONE <PR>` or `HELD <reason>` folded, with the tick's log as evidence.
