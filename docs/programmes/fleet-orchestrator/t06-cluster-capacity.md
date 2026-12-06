+++
type = "research"
mode = "afk"
status = "closed"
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

## Resolution

Relais inspect run `run-661f0cd820798-11f54`, 2026-12-06: read the code
and both programmes' maps and tickets; nothing was run. Inferred items say so.

gist: the host has all three (capacity, launch, watch); the cluster has none yet: no runtime capacity figure, no pod launcher (homelab-offload t02, an-t05 open, its an-t39 and an-t40 closed on origin), no liveness signal (homelab-offload t16).

| | Host | Cluster |
|---|---|---|
| Capacity | `relais programme capacity --json`: `greenharness-slots` cap (`machine.toml` `host_slots`) less claims held; pool kind `Laptop` only (`programme/capacity.rs`) | none at runtime; homelab-offload t05's 2026-10-31 figure (4 CPU / 8 Gi, 8 pods) is stale since the 2026-11-27 upgrade |
| Launch | `relais programme launch`, one `Launcher` (`claude -p --session-id`, `launch/claude_code.rs`); a pod launcher fits the same trait | none in relais; an-t05 (headless session in a Substrate actor) is open and in flight; an-t39 and an-t40 are closed on homelab origin/main (the run read a stale checkout) |
| Liveness | `relais programme watch` (registry, `pgrep`, transcript age), the launchd watcher | none; the probes are host-local, a pod's config dir differs (inferred) |

Gaps and owners: pod launcher, homelab-offload t02 (open); cluster
liveness, homelab-offload t16 (open); cross-node claims, an-t09 (open);
trust bootstrap for ephemeral containers, an-t33. Unowned, filed here:
[t11](t11-cluster-capacity-at-runtime.md) and
[t12](t12-headless-onboarding-refusal.md). `capacity.rs` cites "drive-only
t12" for the pod launcher; the owner is homelab-offload t02 (inferred).
