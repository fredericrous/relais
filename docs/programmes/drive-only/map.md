+++
status = "done"
approved = "2026-12-01"
+++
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

2026-12-04, wave 3 driven from one session. Closed: t13, t21, t22. t14 is open and held.

- **Live state:** the loop runs on the launcher. `relais programme watch` is read at each refill (t21). A launchd job installed by `relais install --watcher --write` resumes a dead driver within about 30 s (t22). t13 measured the first launcher drive: the relay cleared with no `disarm`, parallelism by PR-open spans was 1.00, and the peak was 2 of 3 because other sessions held host slots.
- **Held: t14 ([Retire single-ticket leftovers](t14-retire-single-ticket-leftovers.md)).** It removes `namedTicket`, which needs a live `named.tickets` line in the clear-relay log. The installed plugin was 0.2.0 and logged `named: null`. greenbelay v6.23.2 (PR #378, release PR #380) ships clear-relay 0.3.0; `brew upgrade` and `greenbelay install --write` put 0.3.0 in place on 2026-12-04, but a running session keeps the old plugin until it restarts.
- **Next:** relaunch t14 from a session started after 2026-12-04. Its proof is the relay log of a driver clear in a session that loaded 0.3.0: the `submit` line must hold `named.tickets`. The first clear after this handoff is such a session's start, so the proof comes from the clear after it.
- **Accepted gaps:** as in the wave 2 handoff, plus the follow-ups f65 (due 12-16), f66 (due 12-23), f67 (due 12-11, the watcher's rollback check) and f68 (a failed resume logged; SIGTERM drivers).
- **Host:** memory pressure killed the background `launch` waits twice on 12-03 and 12-04; the ticket sessions kept running and were adopted with `relais programme wait`.
- **Steps for the person:** none new. The leftover temp files under `/var/folders/.../T` and the orphaned processes from wave 2 are still yours to clear.

## Not yet specified

- Whether pods and local headless sessions share one launcher interface, which depends on what agents-many-nodes exposes to a driver.
- A fleet driver across programmes, and a slot cap that comes from cluster capacity. Both wait for t14.

## Out of scope

- A fleet driver across programmes: [One driver per programme](t02-one-driver-per-programme.md) keeps it for after cluster slots exist.
