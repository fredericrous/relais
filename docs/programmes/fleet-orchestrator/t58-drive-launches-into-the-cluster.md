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

## Handoff

2026-12-25: not started. The start gate in the Question does not hold yet:
homelab agents-many-nodes an-t284 reads `open` on homelab's origin/main. No
code, plan or cluster launch was made. t55 and t56 are closed.

- an-t284 can run now: its blocker an-t225 closed on 2026-12-23 and left
  homelab PR 2430 open for its trust check. an-t225 records that neither
  run of that PR (15468, 15469) needed an approval; an-t284 has still to
  confirm it with `approve-run.sh --check-trust 2430`.
- The live proof also needs a relais release that holds t56 (PR #1396). The
  installed 0.122.0 prints no `cluster` object in `capacity --json`, and no
  tag held that merge when read. It then needs `[resources] cluster_seats`
  in machine.toml, whose value was not read here.

Next: once an-t284 reads closed, write the plan from t55's rule ("The rule
t58 builds") and t56's `cluster.free`, on this branch.
