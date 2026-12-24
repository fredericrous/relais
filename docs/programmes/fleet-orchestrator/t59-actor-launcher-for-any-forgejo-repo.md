+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = ["t58-drive-launches-into-the-cluster"]
repos = ["homelab", "relais"]
+++
# The actor launcher serves any Forgejo repository, not only homelab

## Question

From t55 (proposal 2). `homelab/scripts/substrate/ticket-launch/launch.sh`
bakes in homelab: the actor's seed repository, the `relais-actor-bot/homelab`
fork, homelab's kubeconfig and the brief's homelab paths. So under t55's rule
no blue-factory ticket starts in the cluster: blue-factory, beacon-bridge and
charts are on Forgejo, but have no seed or fork in the actor.

What does a launch need per repository (a seed clone in the image or a clone
at start, a `relais-actor-bot` fork, the egress gateway's token for it, the
fork run's standing trust), and how does a repository say it has a cluster
launcher, so t55's eligibility rule counts it? GitHub repositories stay out
(t55).

## Look at

- t55's Resolution and t58's change.
- homelab `scripts/substrate/ticket-launch/launch.sh`,
  `scripts/substrate/relais-actor/Dockerfile` (the seed) and
  agents-many-nodes an-t47 (the bot and its fork) and an-t274 (fork run
  trust).
- The ready tickets of blue-factory that touch only Forgejo repositories.

## Answer looks like

The per-repository steps, applied to one more repository (blue-factory), and
one of its tickets run in an actor through the tick, with its PR shipped.
