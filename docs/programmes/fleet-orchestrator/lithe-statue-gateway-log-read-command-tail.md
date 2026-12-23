+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Correct t51's gateway log read command

Moved from homelab-offload t68 on 2026-12-23, when that programme wound down. In this ticket a bare `tNN` other than its own id means a homelab-offload ticket (`../homelab-offload/`), not one of this map's.

## Question

t63 found two errors in t51's Resolution. Its reading path, `kubectl logs -l`,
defaults `--tail` to 10 even with `--since-time`, so it returns only the last 10
lines of each pod and earlier denials vanish with exit 0. And it says no Loki
exists: Loki runs on the monitor cluster, and the homelab `monitoring/loki`
Service is an empty stub.

## Look at

- t51's Resolution, "Reading path" and "Loki: unusable today".
- t63's Handoff.
- `relais::actor_denials::read` and anything that states how its input is read.

## Answer looks like

t51's reading path carries `--tail=-1` and its Loki statement is corrected.
Whatever documents or feeds `actor_denials::read` states that the read must pass
`--tail=-1`.
