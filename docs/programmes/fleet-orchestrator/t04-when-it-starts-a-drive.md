+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = ["t03-pause-is-machine-readable", "t06-cluster-capacity", "t09-one-driver-per-programme"]
+++
# When the orchestrator starts a drive, and which

## Question

Which programmes may the orchestrator start: approved or standing, not
paused, with a ready due ticket and no live driver? In what order when
several are ready (overdue first, the person's priority, oldest Handoff)?
How many drivers at once, on the host and on the cluster, and from which
capacity figure (`greengate slots`, host load, cluster capacity)? Where
does a driver it starts run, and how does the person stop all of it at once?

## Look at

- The plan "Tickets before follow-ups: standing maps leave slots for ticket
  demand" (branch `feat/standing-yields-ticket-demand`, in flight on
  2026-12-06): it already orders standing maps behind ticket demand.
- The Resolutions of t03, t06 and t09.

## Answer looks like

The eligibility test, the order, the concurrency cap per target, the
capacity source, and the kill switch, each with its recommendation; the
input for the ADR (t05).

## Resolution

decided-by: person, 2026-12-06, every recommendation taken.

gist: it starts a drive for an approved or standing, unpaused map with a ready due ticket and no live driver lease; overdue first, then approved before standing, then idlest; at most 1 orchestrator driver on the laptop (none above 2x cores load), the cluster by its capacity; `relais orchestrator stop|start` is the kill switch.

- **Eligible:** status approved or standing; no held pause (t03); a ready
  ticket due today or earlier; no live driver lease (t09).
- **Order:** programmes with an overdue ticket first; then approved before
  standing (as the in-flight "ticket demand" plan orders slots); then the
  programme idle longest.
- **Concurrency:** at most 1 driver the orchestrator started on the laptop,
  and none while host load is above 2x the core count; on the cluster, as
  many as t11's capacity figure allows. Ticket sessions still count against
  `greengate slots`.
- **Kill switch:** `relais orchestrator stop` writes a stop file every
  target reads: no new drive, no resume, alerts still flow; `relais
  orchestrator start` lifts it. Running sessions are left alone.

Build: [t22](t22-tick-starts-drives.md), [t23](t23-orchestrator-stop-start.md).
