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
- [tough-jar](tough-jar-the-homelab-tick-has-an-operator-identity-on-the.md)'s
  Resolution (the tick's operator identity): mount a projected token with
  audience `relais-primary`, `expirationSeconds: 86400`; set
  `RELAIS_PRIMARY_URL` and `RELAIS_PRIMARY_TOKEN_FILE`; the tick runs one
  relais process per pass (the client reads the token file only at start); and
  the token is exposed to the tick's `claude -p` children unless restricted.
- [violet-nest](violet-nest-the-lease-lost-drive-line-on-a-live-primary-name.md)'s
  Handoff (the node name): a row carries the host's `gethostname`, which in a
  plain Deployment is a pod name that changes at each rollout. Give the pod a
  fixed, recognisable name (`spec.hostname: homelab-tick`, or a StatefulSet),
  and run a build that contains greenlift PR #1607 (merge `6edaa02806`, after
  v0.129.0).

## Answer looks like

The tick running on the homelab, and one measured night with the laptop
closed: a ready ticket of an approved programme started in an actor, its
`DONE <PR>` or `HELD <reason>` folded, with the tick's log as evidence.
