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
- [Why a ready ticket waited 22 hours](t15-ready-ticket-waited-a-day.md): the driver held it against step 4 to avoid CHANGELOG.md conflicts, and a dead driver went unnoticed for 2 h 41 min; new t16 and t17.
- [Release-note conflicts serialise a drive](t16-changelog-conflicts-serialise-a-drive.md): 24 of 26 relais conflicts were `CHANGELOG.md`; a fragment per PR, collected at release (t18); map Decisions lines conflict too (t19).
- [A dead driver or a silent ticket session is noticed](t17-a-dead-driver-is-noticed.md): a launchd watcher checks process liveness and transcript age every 60 s, frees dead claims and resumes a dead driver (t20 to t22); a narrow kill guard (t23).
- [An ADR replaces ADR-0080: drive is the only mode](t04-adr-drive-is-the-only-mode.md): ADR-0092 replaces the head ADR-0091. A driver may clear with sessions running, and the next one adopts them. The clear's bound is left to t11.
- [A PR writes a release-note fragment, a release collects them](t18-changelog-fragments.md): `amont changelog new|collect|check` (6.3.1; v6.3.0 never published, its version bump missed `greenharness.toml`), `tag-release` collects, relais has a warn check; the sibling-merge proof waits for the next relais release.
- [relais launches a ticket as an independent session](t05-launcher-in-relais.md): `relais programme launch` hands the driver's claim to a fresh session id, runs `claude -p --session-id` detached with its result in a file, and prints `DONE`/`HELD`; tried once for real.
- [Map decisions lines no longer conflict](t19-map-decisions-lines-conflict.md): `show` derives the list from Resolutions' `gist:` lines; `check` needs no map line; hand-written lines stay valid.
- [The clear-relay and the nudge speak drive](t08-greenbelay-relay-reads-drives.md): the relay logs `resume <repo> <slug> drive: <ids>` with its programme and ids, and the nudge asks for it; shipped in greenbelay 6.22.0 (PR #373, release v6.22.0).
- [The programme skill describes only the driver](t06-skill-drive-only.md): the one-ticket steps are gone, the driver launches each ticket with `relais programme launch` and starts every ready ticket within capacity; the subagent path is dropped, the wave boundary and 200k rule wait for t11.

## Handoff

2026-12-03, wave 2 driven from one session (2026-12-01 to 12-03), with ticket agents run as subagents of the driver because the launcher did not exist when the wave began. Closed: t04, t05, t06, t07, t08, t09, t11, t12, t15, t16, t17, t18, t19, t20, t23, t24. Nothing is in flight and no ticket is held.

- **Live state:** the loop is built. `relais programme launch` starts a ticket as a detached session (t05, t11). `launches` and `wait` let a fresh driver adopt sessions after a clear (t11). `watch` says which sessions are alive and `--end-dead` frees the dead ones (t20). `capacity` says how many tickets may start (t24). The driver clears past 200k with sessions still running; there is no wave boundary (t11). The skills (`worktree-task`, `merge-when-green`, `tag-release`) end a driver with the drive line and a ticket with its report (t09, skills v0.31.1 through grh v0.16.10). Release notes are fragments under `changes/` (t18), and the map's Decisions come from each closure's `gist:` line (t19).
- **Next, run together as launched sessions:** t13 (drive a real programme and measure it), t21 (the skill reads `watch` at each refill) and t22 (a watcher resumes a dead driver). This is the first drive on the launcher, so t13's relay-log proof of a live clear (steps in t11's Resolution) comes from this drive itself. Use relais newer than v0.100.0: v0.100.0 lacks `launches`, `wait`, `watch` and `capacity`.
- **After them:** t14 needs t13.
- **Accepted gaps:** the clear-relay log of a live driver clear has never been seen (t11). A record with no pid on Windows is judged by its launcher alone (t11). The cluster pool of `capacity` waits on agents-many-nodes and a pod launcher (t12). Follow-ups f65 (one shared liveness check, due 12-16) and f66 (`--end-dead` re-claim count, due 12-23) are filed in follow-ups.
- **Host:** load ran 15 to 150 and memory went low enough for the harness to stop background waits. The push-gate suite takes 30 to 60 min. Known load flakes are listed in the relais inbox.
- **Steps for the person:** about 484k leftover temp files under `/var/folders/.../T` make `relais doctor`'s stray scan take hours; deleting them is your call. The sweep reported five orphaned processes from relais runs (pids 7534, 56339, 61114, 64534, 88575), left alone.

## Not yet specified

- Whether pods and local headless sessions share one launcher interface, which depends on what agents-many-nodes exposes to a driver.
- A fleet driver across programmes, and a slot cap that comes from cluster capacity. Both wait for t14.

## Out of scope

- A fleet driver across programmes: [One driver per programme](t02-one-driver-per-programme.md) keeps it for after cluster slots exist.
