+++
type = "research"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais", "homelab"]
+++
# How the orchestrator reads capacity and starts a session on the cluster

## Question

agents-many-nodes (homelab) moves sessions onto the cluster; an-t05 runs
relais headless in a Substrate actor. Once it lands, how does a supervisor
learn how many sessions the cluster can take now, start a driver or a
ticket session there, and read that session's liveness the way `watch`
reads a local one? What exists today, what an-t05 adds, and what is
missing?

## Look at

- `homelab/docs/programmes/agents-many-nodes/map.md` and its an-t05 ticket.
- `relais/docs/programmes/homelab-offload/map.md`.
- `crates/relais/src/programme/capacity.rs` and `load.rs`: the host's
  capacity figure today.

## Answer looks like

Per target (host, cluster): the capacity figure and its source, the launch
path, the liveness signal. Each gap named with the ticket or programme that
owns it, and a task ticket here for each gap no programme owns.
