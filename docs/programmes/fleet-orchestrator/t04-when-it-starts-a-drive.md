+++
type = "grilling"
mode = "hitl"
status = "open"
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
