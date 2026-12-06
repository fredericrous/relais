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

Build: [t24](t24-loop-judge-session.md), [t25](t25-orchestrator-in-a-pod.md).
