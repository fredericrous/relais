+++
type = "grilling"
mode = "afk"
status = "open"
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
