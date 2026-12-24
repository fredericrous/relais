+++
type = "task"
mode = "afk"
status = "open"
lane = "factory"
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
