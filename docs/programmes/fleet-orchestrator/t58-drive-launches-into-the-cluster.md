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

2026-12-25: the code is built, reviewed and merged (plan
`docs/plans/2026-12-25-drive-starts-cluster-actors.md`, Phases 1 to 6; homelab
PR 2517 for the launcher's exit 75). The live proof, Phase 7, is what is left.

It waits on the person: machine.toml needs the cluster settings, and a guard keeps
agents from writing that file.

1. Install a relais release that holds this change first: relais 0.124.0 and older
   refuse a machine.toml with `[drive.cluster]`.
2. The person adds to `~/.config/relais/machine.toml`:

   ```toml
   [resources]
   cluster_seats = 1

   [drive.cluster.homelab]
   launcher = "/Users/fredericrous/Developer/Perso/homelab/scripts/substrate/ticket-launch/launch.sh"
   fork = "relais-actor-bot/homelab"
   resume = "tail -n 40 ~/.local/state/homelab-ticket-launch/{session}.log"
   ```

   `cluster_seats` goes in the `[resources]` table when there is one already.
3. The person runs
   `relais programme rearm fleet-orchestrator --held --ticket t58-drive-launches-into-the-cluster`.
4. The next session checks `relais programme capacity --json` shows `cluster`,
   lets the tick start one ready ticket of a homelab map (`repos` absent or only
   homelab, no `place`), and records what "Answer looks like" asks. Nobody runs
   `launch` or `ship` by hand. The Mac's load on 2026-12-25 at 19:55, before any
   cluster start: 6.1, 9.2 and 14.4, with 5 of 5 ticket sessions.
