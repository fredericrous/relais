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

2026-12-23: t62 closed (PR #1283): on relais 0.116.0 the hourly reap wrote
`reap.log` with its header and each kept worktree's gate. t44's three
worktrees were removed by hand on 2026-12-16, so no gate kept them.
Filed from t62's leftovers: silky-lotus (a drive pass fails when a worktree
it reads is removed mid-pass) in this map; leafy-tundra (worktree-sweep
removes a live ticket's new worktree) and close-bishop (remove the 0.115.0
keg) in relais follow-ups. The cli-probe 600 s build limit is greenspotter's
lofty-river, already open.

2026-12-20: t49 closed (the tick appends reap's report to
`<state>/orchestrator/reap.log`, 256 KiB plus `reap.log.1`); t62 filed to
read that log after a live tick. t50 closed (PR #1241, merged as 58027369).
Filed from t50: t63 (one owner of the `prog/<slug>/` selection), t64 (an
end-to-end reap test with a fake probe), t65 (cap the probe stderr tail; the
plan's candidate-set wording), t66 (main's Windows check and the cli-probe
gate for #1241 and #1248). Open: t19, t47, t51, t56 to t60, t63 to t66, silky-lotus.

2026-12-19, drained: nothing runs and nothing is ready. Closed since the
previous handoff: t52, t53, t54, t61 (and t55). `relais programme launches`
shows the ticket sessions' last outcomes.

Closed: t01 to t10, t13, t16, t21, t23, t26 to t46, t48, t49, t50, t52 to t55, t61, t62.
Dropped (not reused): t11, t12, t14, t15, t17, t18, t20, t22, t24, t25. Once
installed, the tick drives every approved or standing, unpaused programme;
a model runs only per event (t27).

Held, with reasons:
- [t19](t19-session-notifier.md): hitl. The code is merged; the live proof
  waits on the person's Discord `sessions` webhook
  (`~/.config/relais/discord-sessions-webhook`, absent on 2026-12-17).
- [t47](t47-stranded-backlog-drains.md): afk. Blockers t45 and t46 are closed
  and the installed relais is 0.114.0, which holds both. Its last session
  held on "installed relais is 0.112.0", a stale hold; the next session
  updates that line first.
- [t51](t51-frontier-no-fetch-hangs-agents-many-nodes.md),
  [t56](t56-cluster-seats-in-capacity.md),
  [t60](t60-pass-loads-the-map-once.md): afk, no blocker open, yet not
  ready. Cause found: each one's last session (51 b318f27c, 56 56427bce,
  60 d0aaf979) ended with no DONE or HELD line, the result an error, so the
  drive treats them as failed attempts. Read one session's transcript
  (`claude --resume <id>`) for the error, then relaunch; if all three share
  it, it is one defect to file in follow-ups. (t49 had the same error on
  c35e8e46 and closed on a relaunch; t50 had it on 1b908071 and closed too.)
- [t57](t57-relais-runs-inside-an-actor.md): hitl. The actor image's relais
  grant (rebuild with `origin` set) needs the person's recorded yes.
- [t58](t58-drive-launches-into-the-cluster.md) waits on t56 and homelab
  an-t284; [t59](t59-actor-launcher-for-any-forgejo-repo.md) waits on t58.

Steps only the person can run:
- Confirm the installed orchestrator job runs `programme tick` (t27). Not
  verified: no `relais orchestrator status` exists. If it is not running,
  run `relais orchestrator stop`, `relais install --watcher --write`, then
  `relais orchestrator start`.
- Create the Discord `sessions` webhook, write its URL to
  `~/.config/relais/discord-sessions-webhook` (mode 600), relaunch t19.
- Give or refuse t57's actor-image grant, then relaunch t57.
- Look at the three errored sessions above and clear the failed attempts so
  the drive relaunches them.

The programme stays `approved`, not `done`, until t19, t47, t51, t56 to
t60, t63 to t66 and silky-lotus close.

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
