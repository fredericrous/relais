+++
type = "grilling"
mode = "hitl"
status = "open"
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
