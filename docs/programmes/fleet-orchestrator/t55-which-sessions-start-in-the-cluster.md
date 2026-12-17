+++
type = "grilling"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais", "homelab"]
+++
# Which ticket sessions the tick starts in a cluster actor, and how a launch picks its place

## Question

Asked by the person on 2026-12-17: agents-many-nodes and blue-factory "are
meant to run claude sessions on homelab", yet none does. The tick starts
every ticket session on the Mac. A launch into a cluster actor exists and was
proven once by hand (homelab agents-many-nodes an-t42, closed 2026-12-08, PR
1509): `RELAIS_LAUNCHER=<homelab>/scripts/substrate/ticket-launch/launch.sh`
and `RELAIS_LAUNCHER_RESUME=…` around `relais programme launch`. That
variable is process-wide, and `~/.local/bin/relais-tick-loop` sets none, so
no tick launch ever leaves the Mac.

Decide, as a design tree:

- **Who chooses the place:** a map key (for example `place = "cluster"` in a
  map's front matter), a ticket key, the capacity (the cluster takes what the
  laptop slots cannot), or a mix.
- **Which tickets may go:** what an actor cannot do today (an-t42's
  Resolution): no `relais run` inside (the grant is keyed on `origin`, t57),
  no Go or uv gates, no macOS verdicts, Forgejo only through the
  `relais-actor-bot` fork, and GitHub repositories (relais itself) not at all.
  Which ticket types and repositories that leaves eligible, and how a ticket
  says it needs the Mac.
- **What the launcher reads:** how the drive finds the launcher script and
  its resume command per launch instead of from the environment, and where
  that config lives (machine settings, the map repository).
- **Who ships an actor's PR:** the launching session ships it (homelab
  `docs/merge-bot.md`, after an-t264); a fork PR's run needs the person's
  approval (an-t274). Whether that holds every cluster ticket for the person,
  and what removes it (standing trust, an-t284).

## Look at

- homelab `docs/programmes/agents-many-nodes/an-t42-launch-ticket-session-in-actor.md`
  (Resolution, "Found while running it") and
  `docs/plans/2026-12-08-launch-ticket-session-in-actor.md`.
- homelab `scripts/substrate/ticket-launch/launch.sh`.
- relais: where `launch` reads `RELAIS_LAUNCHER`
  (`crates/relais/src/programme/launch/`), the launcher seam drive-only t05
  built, and follow-ups f126 and f165 (an actor launch record and its
  `.exit` file).
- drive-only t12's Resolution (one capacity figure over two pools).
- `~/.local/bin/relais-tick-loop` (the tick runs from a herdr pane because
  launchd children cannot reach the LAN proxy).

## Answer looks like

One line per branch of the tree with its answer and `decided-by: agent`, then
the rule a drive pass applies to pick the place of one launch, written so
t58 can build it. Name the tickets that, under that rule, would go to the
cluster today across agents-many-nodes and blue-factory.

## Resolution

gist: an eligible ticket (every repository it touches has a cluster launcher, today homelab only, and no `place = "mac"`) starts in a cluster actor whenever a cluster seat is free, else on the Mac; the drive picks the launcher from machine settings, and ships an actor's fork PR itself with `greengate ship` before folding it as DONE.

decided-by: the person (1 to 4, accepted) and agent (D1 to D3, ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/t55-which-sessions-start-in-the-cluster.md

Grilled with the person on 2026-12-17 in one proposal round; they accepted
every recommendation ("let's go with these recommendations").

Facts the round stood on (read 2026-12-17):

- `homelab/scripts/substrate/ticket-launch/launch.sh` serves homelab only:
  the actor's seed repository is homelab, it pushes to the
  `relais-actor-bot/homelab` fork, its kubeconfig is homelab's, and only
  CLIProxyAPI and Forgejo are reachable from the actor.
- An actor never merges. Its report is always
  `HELD fork-pr awaiting checks and merge: <PR URL>`.
- `relais-actor-bot` is trusted always on homelab (an-t79, an-t274), so its
  fork runs should start with no approval. That is unchecked on a live PR:
  agents-many-nodes an-t284.
- Ready on 2026-12-17: agents-many-nodes had 9 tickets whose `repos` is
  homelab alone (16 ready in all); blue-factory had 4 ready, each touching
  relais, greenbelay, skills, decisions or beacon-bridge.
- relais reads `RELAIS_LAUNCHER` once per process
  (`crates/greenlift-programme/src/programme/launch.rs`, `LAUNCHER_ENV`), and
  `~/.local/bin/relais-tick-loop` sets none.

Branches:

- D1, where the launcher comes from: machine settings hold a `cluster`
  launcher entry (program path and its resume command, as
  `RELAIS_LAUNCHER` and `RELAIS_LAUNCHER_RESUME` hold today); the drive picks
  the entry per launch. Mac launches are unchanged; the tick loop needs no
  environment. decided-by: agent (ADR-0080)
- D2, claim and liveness: unchanged from an-t42. `launch.sh` on the Mac
  holds and refreshes the claim; `watch` reads the actor record's `.exit`
  file (f165). decided-by: agent (ADR-0080)
- D3, a cluster launch that fails before its actor starts: the ticket goes
  back to the Mac on the next pass, keeps its claim, and is not retried in
  the cluster that UTC day. decided-by: agent (ADR-0080)
- 1, how a launch picks its place: a ticket is eligible when every
  repository in its `repos` has a cluster launcher and it carries no
  `place = "mac"`. An eligible ticket starts in the cluster whenever t56's
  figure shows a free seat, else on the Mac; every other ticket stays on the
  Mac. The person's reason is the Mac's load (average 235 on 2026-12-17), so
  the cluster takes eligible work first, not only the overflow. accepted
- 2, which repositories: homelab only for t58. Generalising `launch.sh` to
  any Forgejo repository (blue-factory, beacon-bridge, charts) is
  [t59](t59-actor-launcher-for-any-forgejo-repo.md). GitHub repositories
  (relais, greenbelay) stay on the Mac: an actor cannot reach GitHub, and
  opening it would widen the egress fence. accepted
- 3, an actor's `HELD fork-pr …: <PR>`: the drive runs `greengate ship <PR>`
  from the Mac (it waits for the checks and merges as the person, homelab
  `docs/merge-bot.md`), then folds the ticket as `DONE <PR>`. Checks that
  wait for an approval hold the ticket and page. The actor gets no merge
  path. t58 waits for agents-many-nodes an-t284 to confirm the always-on
  trust on a live actor PR. accepted
- 4, tickets that need relais runs, Go or uv gates, or a macOS verdict:
  every eligible ticket goes by default; a ticket opts out with
  `place = "mac"` in its front matter, written by its author or by the fold
  after a cluster run held for a missing tool. t57 shrinks the list later.
  accepted

The rule t58 builds, for one launch in a drive pass:

1. `place = "mac"` on the ticket, or any repository in `repos` without a
   `cluster` launcher entry: launch on the Mac.
2. Else, a cluster launch failed for this ticket earlier this UTC day (D3):
   the Mac.
3. Else, t56's figure shows a free cluster seat: launch through the
   `cluster` launcher entry.
4. Else: the Mac, under the Mac's own capacity.

An actor's report `HELD fork-pr …: <PR>` is not a hold: ship the PR, then
fold `DONE <PR>`.

Under this rule on 2026-12-17, the 9 homelab-only ready tickets of
agents-many-nodes would go to the cluster; nothing of blue-factory would,
until t59.

Consequences: `place` is a new optional ticket key (`"mac"` only, for now),
which `relais programme check` learns in t58. t58 is also blocked, outside
this repository, by homelab agents-many-nodes an-t284.
