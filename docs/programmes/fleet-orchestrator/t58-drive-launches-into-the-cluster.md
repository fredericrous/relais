+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
blocked_by = ["t55-which-sessions-start-in-the-cluster", "t56-cluster-seats-in-capacity"]
repos = ["relais", "homelab"]
+++
# The tick starts a ready ticket in a cluster actor and folds its report

## Question

Build t55's placement rule into the drive pass, and prove it on one real
ticket: the tick (not a hand launch) claims a ready ticket t55's rule places
in the cluster, starts it through the actor launcher, watches it alive, reads
its `DONE <PR>` or `HELD <reason>` back, and the event's model run folds it as
it folds a Mac session. A cluster launch that fails before the actor starts
falls back to the Mac or waits, as t55 decides; it never loses the claim.

From t55's Resolution: the drive reads the `cluster` launcher from machine
settings, honours a ticket's `place = "mac"` (and `relais programme check`
learns the key), and treats an actor's `HELD fork-pr …: <PR>` as a PR to
ship with `greengate ship`, then folds `DONE <PR>`. Outside this repository
it waits on homelab agents-many-nodes an-t284 (the actor bot's always-on
fork-run trust, confirmed on a live PR): start it only once an-t284 reads
closed.

## Look at

- t55 and t56's Resolutions.
- relais: the drive pass (`relais programme drive`), `launch --detach`, and
  `watch` on actor records (f165 reads the `.exit` file).
- homelab `scripts/substrate/ticket-launch/` and an-t42's run (what the Mac
  holds while an actor works: the waiting `launch.sh`, the claim refresh
  every 50 min).

## Answer looks like

The merged change; one tick pass line showing a cluster launch; the actor's
session id, its PR and the fold's commit; `relais programme launches` listing
it as an actor; and the Mac's load during the run (the reason the person
asked for this).
