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

held: the person must add `[drive.cluster.homelab]` to machine.toml (a guard refuses agent edits to that file); the live proof, Phase 7 of the plan, waits on it.

2026-12-26: the code is built, reviewed, merged (#1416; homelab PR 2517 for the
launcher's exit 75) and released in v0.125.0, which is installed on the Mac (plan
`docs/plans/2026-12-25-drive-starts-cluster-actors.md`, Phases 1 to 6).
`cluster_seats` is set: `relais programme capacity --json` shows `cluster` with 4
seats, 0 running. A drive dry run on homelab agents-many-nodes still sends no
ticket to the cluster.

1. The person adds to `~/.config/relais/machine.toml`:

   ```toml
   [drive.cluster.homelab]
   launcher = "/Users/fredericrous/Developer/Perso/homelab/scripts/substrate/ticket-launch/launch.sh"
   fork = "relais-actor-bot/homelab"
   resume = "tail -n 40 ~/.local/state/homelab-ticket-launch/{session}.log"
   ```

   Remove the table before any downgrade: relais 0.124.0 and older refuse the file.
2. The person runs
   `relais programme rearm fleet-orchestrator --held --ticket t58-drive-launches-into-the-cluster`.
3. The next session lets the tick start one ready ticket of a homelab map (`repos`
   absent or only homelab, no `place`; on 2026-12-26 `spunky-paddle` and
   `tart-kelp` of agents-many-nodes fit), and records what "Answer looks like"
   asks. Nobody runs `launch` or `ship` by hand. The Mac's load on 2026-12-25 at 19:55, before any
   cluster start: 6.1, 9.2 and 14.4, with 5 of 5 ticket sessions.
