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

Build: t22 (dropped 2026-12-06), [t23](t23-orchestrator-stop-start.md).

### Revised 2026-12-06

decided-by: person, 2026-12-06 (re-chart toward full autonomy).

gist: no driver sessions to count: the tick drives every eligible programme in t04's order and starts ticket sessions while `greengate slots` has room; the load rule is dropped; the kill switch stays and gains a spend ceiling.

- **Eligible:** as above, except that "no live driver lease" becomes "no
  other drive pass holds the programme lock" (no lease is built, t09).
- **Order:** unchanged.
- **Concurrency:** the tick is the driver, so "1 orchestrator driver on
  the laptop" is moot. Ticket sessions start while `relais programme
  capacity` reports free slots, in t04's order across programmes. The
  "none above 2x cores load" rule is dropped: slots are the one figure.
- **Kill switch:** unchanged, plus a spend ceiling that trips it
  ([t23](t23-orchestrator-stop-start.md)).

Build: [t27](t27-tick-drives-programmes.md), [t23](t23-orchestrator-stop-start.md).
