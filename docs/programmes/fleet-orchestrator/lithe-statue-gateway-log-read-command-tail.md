+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: t51's gateway log read now passes `--tail=-1` (the default with `-l` is the last 10 lines of a pod) and no `--prefix`, its Loki statement says Loki runs on the monitor cluster and was down, and `actor_denials`' module doc states what the read must do.

Measured 2026-12-23 on the homelab gateway, read only, since 2026-12-21: 10 lines by default, 2158 with `--tail=-1`, and with `--prefix` added no line starts with `{` or `[egress]`, so t51's own advice for a second pod would have emptied the parse. No code consumes `actor_denials::read` yet, so its module doc is the one place that documents its input. The Loki state (a full disk) is t63's measure of the same day, not rechecked: this host has no monitor cluster context.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/lithe-statue-gateway-log-read-command-tail.md
