+++
status = "proposed"
+++
# Fleet orchestrator

## Destination

A supervisor outside any Claude session keeps every Claude session moving,
on this host and on the homelab cluster. It notices a dead, silent or
waiting driver or root session, resumes or relays what is safe to, and
alerts the person on the rest. When slots free up, here or on the cluster,
it starts the next ready drive itself, unless a programme is paused, under
an ADR that replaces ADR-0092's "starting a programme is the person's call".

## Notes

- Asked by the person on 2026-12-06: "an agent that is the orchestrator and
  babysits all Claude sessions", root sessions included. The person chose
  the full orchestrator (it starts drives), the cluster in scope, and this
  map in relais.
- Read first: ADR-0092 (`decisions/docs/adr/0092-drive-is-the-only-mode.md`),
  the "Drive a programme" section of `claude-plugin/skills/programme/SKILL.md`,
  and drive-only t17 and t22 (`docs/programmes/drive-only/`).
- What exists: the watcher of drive-only t22, a launchd job
  (`relais install --watcher --write`) that runs
  `relais programme watch --all --end-dead --resume` every 60 s. It frees the
  claims of dead sessions and resumes a dead driver at most once per 10 min.
  It sees only sessions that hold a claim; root sessions hold none. It was
  installed on this host on 2026-12-06 with relais 0.104.0 (the host had
  run 0.102.0, without it).
- A pause today is prose at the top of a map's `## Handoff` (the relais
  and decisions follow-ups drives are paused until homelab
  agents-many-nodes an-t05 closes). No tool reads it. An orchestrator that
  starts drives must read a pause first, so [t03](t03-pause-is-machine-readable.md)
  blocks any drive start.
- Load: on 2026-12-05 the laptop ran 14 claude processes at load 56 to 332.
  An orchestrator that starts work must not make that worse; capacity on
  the cluster is the way out (agents-many-nodes, homelab-offload).
- Open follow-ups that sit in this space and stay where they are:
  follow-ups f68 (a failed resume is logged, SIGTERM'd drivers) and f69
  (launch status in the pane).

## Decisions so far

## Not yet specified

- The spend ceiling across drives the orchestrator starts: follow-ups f51
  caps interactive spawns; whether that cap or a new one bounds a whole
  fleet of drives is open until t04 says how many drives run at once.
- How the person stops the orchestrator at once (a kill switch), and how
  that differs from pausing one programme.
- The driver lease of t17 is host-local: what the orchestrator does when two hosts (this laptop and a cluster pod)
  both see the same dead session.
- Whether the orchestrator files its own findings (a session that keeps
  dying, a ticket held for days) as tickets, and in which map.

## Out of scope

- Sessions of other agents than Claude Code (Codex, local models).
- Supervisors for Linux or Windows hosts: launchd on this Mac, and the
  cluster's own scheduler, are the two places it runs.
