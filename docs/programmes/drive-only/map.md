# Drive only

## Destination

A programme is run only by a driver. Single-ticket mode is gone from the
skill, the hooks and the handoff text. The driver starts each ready ticket as
an independent session, never as its own subagent, so it clears itself at any
moment, not only when nothing is in flight. Ready tickets that do not depend
on each other run together up to the host's free slots. This runs in
production on a real programme and its parallelism is measured.

## Notes

- Read first: ADR-0080 (`decisions/docs/adr/0080-an-approved-programme-runs-to-the-end.md`), the plan `decisions/docs/plans/2026-11-21-approved-programmes-run-without-person.md`, the "Drive a programme" section of `claude-plugin/skills/programme/SKILL.md`.
- Measured 2026-12-01: of 100 relays that named a ticket, one was a drive; the homelab drive of agents-many-nodes relayed 8 wave boundaries unattended and peaked at 3 concurrent tickets, the cap. The first reading blamed the wave boundary for low parallelism; [t10](t10-handoff-pr-fast-path.md) found the boundaries cost about 2 percent of wall time and that the loss is inside waves (t15). The parallelism figure of 0.49 does not reproduce (the same spans give about 2.1), so t13 fixes its method before comparing.
- Two decisions are the person's, taken 2026-12-01: ticket agents are independent sessions (t01), and one driver runs one programme (t02).
- The host has 6 cores and a slot cap of 3; raising the cap on the laptop makes the load worse. Capacity growth comes from `homelab-offload` and `agents-many-nodes`.

## Decisions so far

- [Ticket agents are independent sessions](t01-agents-are-independent-sessions.md): pods once agents-many-nodes lands, headless local sessions until then.
- [One driver per programme](t02-one-driver-per-programme.md): a fleet driver waits until capacity comes from cluster slots.
- [Why a wave boundary waits a whole CI cycle](t10-handoff-pr-fast-path.md): it does not, about 2 percent of wall time; the Handoff stays in git; the loss is inside waves (t15).
- [How a driver launches and watches an independent ticket session](t03-launch-an-independent-session.md): `claude -p --session-id`, the driver claims under the ticket session's id, the record gap disappears, slots need the driver's own list.

## Handoff

2026-12-01: charted from a conversation, nothing built yet. First: t03, the research into launching an independent session.

## Not yet specified

- Whether pods and local headless sessions share one launcher interface, which depends on what agents-many-nodes exposes to a driver.
- A fleet driver across programmes, and a slot cap that comes from cluster capacity. Both wait for t14.

## Out of scope

- A fleet driver across programmes: [One driver per programme](t02-one-driver-per-programme.md) keeps it for after cluster slots exist.
