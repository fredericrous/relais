---
status: done
branch: prog/fleet-orchestrator/t56-cluster-seats-in-capacity
repos: [relais]
ticket: relais:fleet-orchestrator/t56-cluster-seats-in-capacity
---
# `relais programme capacity` counts the cluster's free actor seats

## Goal

The drive reads one free count over two pools (drive-only t12). Add the
cluster pool: the figure is running actors in the Substrate atespace
(`kubectl-ate get actors -a probe`, rows not Suspended, Terminated or Failed)
against a cap the person sets as `[resources] cluster_seats` in machine.toml.
Not the namespace quota (homelab-offload t05 has not landed: `substrate-workers`
holds no ResourceQuota on 2026-12-17) and not CLIProxyAPI spend (that is the
Mac-side budget of t28 and t34, not a seat). `capacity --json` adds a
`cluster` object `{cap, running, free, source, unread?}`; the top-level `free`
stays the laptop's, so a full cluster starts nothing there and the laptop's
slots stay free.

## Steps

1. `ResourceSettings` gains `cluster_seats` and `cluster_atespace` (default `probe`).
2. `ClusterSeats`, `count_actors` in `greenlift-programme` capacity; `Capacity.cluster`.
3. `capacity` lists actors with `$KATE` (default `kubectl-ate`), 20 s bound;
   an unreadable cluster has 0 free and says why (`unread`).
4. Tests: unit (count, never negative) and CLI (full cluster, free laptop;
   unreadable cluster; no cap, no pool).

## Code review

- relais: none — one read-only pool beside the laptop's
