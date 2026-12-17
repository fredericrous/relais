+++
status = "approved"
approved = "2026-12-06"
+++
# Fleet orchestrator

## Destination

Every programme drives itself with no person in the loop. A relais tick,
deterministic and outside any Claude session, is the driver of every
approved or standing, unpaused programme: it refills ticket sessions from
the frontier as slots free, frees and resumes dead sessions, and relays
stuck `next:` lines. A model runs only when an event needs judgement (a
ticket's report to fold into its map, a session that ended without one),
as one short fresh `claude -p` with that ticket as its context. Session
state comes from hooks, so nothing waits out a timer to learn it. The
person reads one daily digest, is paged only for what nothing else can
do, and holds a kill switch and a spend ceiling. An ADR replaces
ADR-0092's "starting a programme is the person's call".

## Notes

- Asked by the person on 2026-12-06: "an agent that is the orchestrator and
  babysits all Claude sessions", root sessions included.
- Re-charted 2026-12-06 at the person's request ("goal is full autonomy
  without human, no need for so many or so long timers, use the model
  efficiently, do not code what we do not need"). What changed:
  - The drive loop's steps 0 to 3 and 5 to 7 (watch, frontier, capacity,
    claim, launch, exit codes) are bookkeeping a model was executing from
    prose. The tick runs them; a model is called per event (t27). This
    drops the driver lease (t17), the long-lived headless driver and its
    200k relay (t18), the tick-starts-a-driver ticket (t22) and the `/loop`
    judge session (t24).
  - Sessions with a terminal attached are left to the person, so the
    clear-relay's outside submit (t20) is dropped.
  - Session state is read from hooks (t26) instead of transcript age and
    waits; t01 had read only signals from outside the process.
  - The pause tickets t13 to t15 are one ticket (t13).
  - The cluster tickets (t11, t12, t25) waited in `## Not yet specified`
    until homelab agents-many-nodes an-t41 and homelab-offload t02 and t16
    landed; on 2026-12-17 the session path was charted as t55 to t58 (see
    there).
  - Dropped ids (t11, t12, t14, t15, t17, t18, t20, t22, t24, t25) are not
    reused.
- Read first: ADR-0092 (`decisions/docs/adr/0092-drive-is-the-only-mode.md`)
  and the "Drive a programme" section of `claude-plugin/skills/programme/SKILL.md`.
- What exists: the watcher of drive-only t22, a launchd job
  (`relais install --watcher --write`) that runs
  `relais programme watch --all --end-dead --resume` every 60 s. It frees
  the claims of dead sessions and resumes a dead driver. It sees only
  sessions that hold a claim. It is the tick this map grows.
- A pause today is prose at the top of a map's `## Handoff` (the relais
  and decisions follow-ups drives are paused until homelab
  agents-many-nodes an-t41 closes). No tool reads it, so the tick cannot
  start a drive before [t13](t13-pause-key-and-resolver.md) lands.
- Load: on 2026-12-05 the laptop ran 14 claude processes at load 56 to
  332. `greengate slots` is the one capacity figure; no second load rule.
- Open follow-ups that sit in this space and stay where they are:
  follow-ups f68 (a failed resume is logged, SIGTERM'd drivers) and f69
  (launch status in the pane).

## Handoff

2026-12-17: t54 closed (#1167): each session state line carries the session's name, and `relais find-session <name> [--json]` finds an ended session by it. Filed t72 in greenbelay's follow-ups map (a `SendMessage` to an ended name is refused or warned about, and `work-overlap` stops listing it as live), the follow-up its Resolution left unfiled. Nothing in Not yet specified or Out of scope changed.

2026-12-17: t52 closed (a drive fetches each repository once; round still ~13 min, t53 filed). The programme
is drained: nothing runs and nothing is ready. Open: t19, t47, t49, t50, t51, t53.

Later on 2026-12-17, charted at the person's request: the cluster as a second
target, t55 to t59. t55 closed the same day, grilled with the person (eligible
homelab tickets start in the cluster first; the drive ships the actor's fork
PR). t56 and t57 are ready; t58 waits on t56 and on homelab an-t284; t59
(any Forgejo repository) waits on t58. t57 is hitl: the actor image's relais
grant needs the person's yes.

Closed: t01 to t10, t13, t16, t21, t23, t26 to t46, t48, t52, t54. Dropped
(not reused): t11, t12, t14, t15, t17, t18, t20, t22, t24, t25. Once
installed, the tick drives every approved or standing, unpaused programme;
a model runs only per event (t27).

Held, with reasons:
- [t19](t19-session-notifier.md): hitl. The code is merged; the live proof
  waits on the person's Discord `sessions` webhook. The file
  `~/.config/relais/discord-sessions-webhook` was absent on 2026-12-17.
- [t47](t47-stranded-backlog-drains.md): afk. Its blockers t45 and t46 are
  closed, and the installed relais is 0.114.0 (checked 2026-12-17), which
  holds both. Its own `## Handoff` still reads "installed relais is 0.112.0",
  a stale hold; the next session that picks up t47 updates that line first.
- [t49](t49-tick-writes-reap-report-to-log.md),
  [t50](t50-reap-reports-skipped-launches-timeout.md),
  [t51](t51-frontier-no-fetch-hangs-agents-many-nodes.md): afk. Their front
  matter names no blocker and they carry no held line, yet the drain reports
  each not ready. The cause is not recorded and is an open diagnosis: check
  for a leftover claim, a pause, a budget brownout or a capacity gate.

Steps only the person can run:
- Confirm the installed orchestrator job runs `programme tick` (t27). Not
  verified from this session: no `relais orchestrator status` exists, and
  the launchd check returned nothing. If it is not running, run
  `relais orchestrator stop`, `relais install --watcher --write`, then
  `relais orchestrator start`.
- Create the Discord `sessions` channel and its webhook, set the phone's
  notifications for it to All Messages, write the URL to
  `~/.config/relais/discord-sessions-webhook` (t19 step 1, mode 600), then
  relaunch t19.
- Once the job runs, relaunch t47 (it drains the stranded backlog).

The programme stays `approved`, not `done`, until t19, t47, t49, t50, t51, t53
and t56 to t59 close.

Spend: the daily ceiling was lifted by the person on 2026-12-08 and
2026-12-09; t28 and t34 replace it with a graded budget once installed.

## Decisions so far

- t02, t04, t07 revised by the person on 2026-12-06 (see each
  Resolution's "Revised" part): the tick drives, a model runs per event,
  attached sessions are the person's, no load rule beside slots.

## Not yet specified

- The cluster as a second target was charted on 2026-12-17, at the person's
  request: an-t42 proved a ticket session in a cluster actor, and actor
  liveness exists (an-t49, f165), so it no longer waits on homelab-offload
  t02 and t16, which are about relais worker runs in pods. Tickets:
  [t55](t55-which-sessions-start-in-the-cluster.md) (which sessions go and
  how a launch picks its place),
  [t56](t56-cluster-seats-in-capacity.md) (cluster seats in `capacity`, was
  t11), [t57](t57-relais-runs-inside-an-actor.md) (relais runs inside an
  actor, was t12 and an-t33; hitl for the image grant) and
  [t58](t58-drive-launches-into-the-cluster.md) (the tick launches into the
  cluster, proven on a real ticket) and
  [t59](t59-actor-launcher-for-any-forgejo-repo.md) (the actor launcher for
  any Forgejo repository).
- A tick in a pod (was t25), and with a tick on two hosts, which one owns a
  programme. Not before t58 closes.

## Out of scope

- Sessions of other agents than Claude Code (Codex, local models).
- Supervisors for Linux or Windows hosts: launchd on this Mac, and the
  cluster's own scheduler later, are the places it runs.
- A long-lived Claude session that supervises the fleet.
