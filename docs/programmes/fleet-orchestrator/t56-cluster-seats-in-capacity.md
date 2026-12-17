+++
type = "task"
mode = "afk"
lane = "factory"
status = "closed"
blocked_by = ["t55-which-sessions-start-in-the-cluster"]
repos = ["relais", "homelab"]
+++
# `relais programme capacity` counts the cluster's free actor seats

## Question

This was t11 (dropped, not reused). drive-only t12 decided that the driver
reads one free count over two pools, laptop slots and cluster seats, and that
the cluster pool waits on agents-many-nodes. Actors now run (an-t42), so the
pool can be counted. What figure says how many more actors may start now:
running actors in the Substrate namespace against a cap, the namespace quota
(homelab-offload t05), or CLIProxyAPI's spend headroom? And how does
`capacity --json` report it, so the drive starts cluster launches without
taking laptop slots?

## Look at

- `relais programme capacity` and drive-only t12's Resolution.
- homelab-offload t05 (the namespace quota that spares services and Forgejo
  runners) and t09 (the pod floor).
- homelab `scripts/substrate/` (how an actor is listed, `kubectl get actors`
  in its atespace) and the `substrate-workers` namespace.
- fleet-orchestrator t06's Resolution (the host has capacity, launch and
  watch; the cluster had none).

## Answer looks like

The figure, its source and its cap, with one live reading; the
`capacity --json` field it adds; a test that holds a full cluster pool
starting nothing in the cluster while laptop slots stay free.

## Resolution

gist: the cluster pool is actors running in the Substrate atespace (`kubectl-ate get actors -a probe`, not Suspended, Terminated or Failed) against `[resources] cluster_seats` in machine.toml; `capacity --json` adds `cluster {cap, running, free, source, unread?}` beside the unchanged laptop `free`, and a cluster it cannot list has 0 free.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/t56-cluster-seats-in-capacity.md

- Figure: running actors against a cap. The namespace quota is not usable:
  on 2026-12-17 `substrate-workers` holds no ResourceQuota (homelab-offload t05
  has not landed; `kubectl get resourcequota -A` lists none there). CLIProxyAPI
  spend is the Mac-side budget (t28, t34), not a seat. The two gvisor worker
  pods (`replicas: 2`) are a hint for the cap, which the person sets.
- Source: `$KATE` (default `kubectl-ate`, as homelab's `launch.sh`) `get
  actors -a <atespace>`, atespace `cluster_atespace` (default `probe`), 20 s bound.
- Cap: `cluster_seats`, unset by default, so nothing changes until the person
  sets it; with no cap there is no `cluster` object and t58 starts nothing in
  the cluster.
- Live reading, 2026-12-17: `kubectl-ate get actors -a probe` listed 0 actors,
  so `cluster` would read `running 0, free = cap`.
- JSON: top-level `free` stays the laptop's, so a full cluster starts nothing
  in the cluster and leaves laptop slots free, and the reverse (tests
  `a_full_cluster_pool_leaves_the_laptop_slots_free`,
  `a_cluster_that_cannot_be_listed_has_no_free_seat`).
- Plan: docs/plans/2026-12-17-cluster-seats-in-capacity.md. Follow-up for t58:
  the drive reads `cluster.free`, and decrements it per cluster launch in a pass.
