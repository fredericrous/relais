+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A hand driver cannot claim or launch on a map the tick drives

## Question

Decided by the person on 2026-12-13: on a map the tick drives, the hand
driver is the one that backs off, never the tick. ADR-0097 makes the tick the
only driver of every `approved` or `standing`, unpaused programme ("there is no
driver session"; a second pass, "a person's by hand included, does nothing"),
and ADR-0092 says one driver per programme "holds by practice", since nothing
enforces it.

Seen live on 2026-12-13. homelab `agents-many-nodes` was set `approved` (homelab#1804),
and the tick started passes on it. Meanwhile the interactive session `63fb206c`
(`claude --resume`, alive for 15 hours) had been hand-driving the map while it
was legacy, and still held three launched ticket sessions (an-t183, an-t193,
an-t204, each `launch.json` naming `driver: 63fb206c…`). The drive lock
(`drive::lock_path`, held by one `drive` pass) only keeps two `drive` passes
apart. A session that runs `relais programme claim` and `relais programme
launch` itself never takes it, so it drives beside the tick unseen: the
claims keep both off one ticket, but they fill slots in two orders.

How should `claim` (and `launch`, for a claim already held) refuse a session
that is not inside a tick or `drive` pass, on a map whose status is `approved`
or `standing`, while a `legacy`-free fleet keeps hand passes possible where
ADR-0097 allows them (`proposed` maps never; a paused map as today)?

## Look at

- `crates/relais/src/cli/programme/claim.rs` and `launch.rs` (`refuse_paused`
  is the existing refusal of the same shape), `drive.rs` (`pass`, how it
  calls `claim` and `launch --detach` with `--driver`), and
  `relais::programme::drive::lock_path`.
- How a pass could prove itself to its child commands: the drive lock is
  close-on-exec, so a child sees it busy; an explicit token or environment
  variable set by the pass is another way. Choose one and say why.
- `relais programme drive <map>` run by hand: it takes the same lock, so it
  stays allowed and does nothing while the tick's pass runs.
- What the refusal prints: the map is driven by the tick, nothing was
  claimed, and how to stop it (`pause` the map) if the person wants to drive
  it by hand.
- Tickets already launched by a hand driver before the change: they keep
  running; `launches` and `watch` must still settle them.

## Answer looks like

A merged change after which, on an `approved` or `standing` map, a `claim`
or `launch` from a session that is not in a drive pass exits non-zero with a
refusal that names the tick, writes no claim and starts nothing; a tick pass
still claims and launches as before; a paused map behaves as today. Tests
cover the refused hand claim, the pass's own claim, a hand `drive` pass, and
a paused map. ADR-0092's "holds by practice" line is amended in decisions
(or a follow-up filed there) to say it is enforced.

## Resolution

gist: on an approved or standing map, `claim` and `launch` refuse (exit 8, nothing written or started) unless the drive pass sets `RELAIS_DRIVE_PASS=1`.

- Proof: an environment variable, not the drive lock. A child sees the lock busy whoever calls, so a hand `claim` during a tick pass cannot be told from the pass's own; the pass sets the variable on the children it runs (`SelfExec`), and `with_environment` strips it from the ticket session it launches. A person can forge it: this enforces the practice, it is not a security boundary.
- A ticket session refreshing its own live claim on its own ticket still passes (as on a pause). A legacy map, a paused map and a proposed map behave as before; a hand `drive` runs the same pass and stays allowed.
- Refusal text: `relais: refused: <repo> <slug> <id>: <slug> is driven by the tick`, `nothing claimed, nothing started`, and the `pause` key to set in map.md.
- Tickets a hand driver launched earlier keep running; `launches` and `watch` call neither command.
- Follow-up for decisions: ADR-0092's "holds by practice" line should say it is enforced for tick-driven maps (this repository cannot amend the record from a ticket).
- Accepted: the pass's other children (herdr viewer panes, `reap`) inherit the variable, as does anyone who exports it; a hand `claim` from such a shell passes. Follow-ups to file: strip the variable in the herdr spawn; a release-note line that a hand `claim`/`launch` on an approved or standing map now exits 8; `--help` text naming the variable.
- Plan: docs/plans/2026-12-15-hand-driver-backs-off-tick-maps.md.
