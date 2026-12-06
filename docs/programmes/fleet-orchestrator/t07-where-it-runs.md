+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = ["t01-root-session-states", "t06-cluster-capacity", "t10-headless-driver-keeps-driving"]
+++
# What the orchestrator is, and where it runs

## Question

Is the orchestrator the watcher's launchd tick grown (deterministic, in
relais, no model), a long-lived Claude session on `/loop` (judgement, but it
dies with its process and needs its own supervisor), or both: a relais tick
that acts on what rules decide and starts a short Claude session only for a
judgement call? Where does it run once the cluster takes sessions: on the
laptop, in a pod, or one on each?

## Answer looks like

The shape, with what runs in the tick and what goes to a model; where each
part runs; who restarts it if it dies.

## Resolution

decided-by: person, 2026-12-06, in two grilling rounds.

gist: both: a deterministic relais tick (the watcher grown) acts on every rule t02 and t04 set and supervises a long-lived Claude `/loop` session that judges only the ambiguous cases; launchd on the laptop now, a pod per target later; launchd and Kubernetes restart them.

- **The tick** (relais, no model): reads session states, frees, resumes,
  relays, starts drives and sends alerts by rule, and restarts the `/loop`
  session when it is dead.
- **The `/loop` session** (Claude): every ~20 min reads the tick's action
  log and session states and handles what rules cannot: stuck or thinking,
  the daily digest, filing findings as tickets. It may pause a programme or
  run `relais orchestrator stop`, and never starts a drive itself.
- **Where:** launchd on the laptop now; once an-t05 and t11 land, one in a
  cluster pod too, each starting drives on its own target and watching its
  own sessions.
- **Restart:** launchd's interval on the laptop, a Deployment on the
  cluster; a stale `last-tick` shows in the digest.

Build: t24 (dropped 2026-12-06), t25 (dropped 2026-12-06).

### Revised 2026-12-06

decided-by: person, 2026-12-06 ("use the model efficiently and do not code
what we do not need").

gist: the tick alone, no `/loop` session: the relais tick is the driver of every programme and calls one short fresh `claude -p` per event that needs judgement, through relais's model choice; the digest is plain code; launchd on the laptop, the cluster later.

- **The tick:** everything t07 gave it, plus the drive loop's bookkeeping
  (t27).
- **The model:** a fresh `claude -p` per event (a report to fold, a session
  that ended without one, a headless session found waiting), with the
  ticket and the event as its whole context, small model for a clean
  `DONE`, larger for `HELD` or no report. No long-lived session, so no
  restart, no 20 min poll and no context hand-off.
- **Digest:** a summary of the action log written by code.
- **Where:** launchd on the laptop. The pod is fog until the cluster
  programmes land.

Build: [t27](t27-tick-drives-programmes.md).
