+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Recheck Loki on the monitor cluster

## Question

lithe-statue's Resolution (fleet-orchestrator map, closed) states Loki's state
as t63 measured it on 2026-12-23: Loki runs on the monitor cluster and its disk
was full. That measure was not rechecked, because the host that closed the
ticket has no monitor cluster context. Is Loki on the monitor cluster still
down, and why?

## Look at

- lithe-statue's Resolution, "Loki state" paragraph
  (docs/programmes/fleet-orchestrator/lithe-statue-gateway-log-read-command-tail.md).
- t63's Handoff (homelab-offload map, the Loki statement).

## Answer looks like

Current Loki status on the monitor cluster (pods, PVC usage, last ingest time),
read only. If it is still down, the cause and the fix are filed as a ticket
here; if it is up, lithe-statue's Loki statement is corrected to say so.
