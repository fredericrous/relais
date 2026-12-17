+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["homelab"]
+++
# The Destination's caps and `relais-batch` priority apply to actors

## Question

t05's `relais` namespace (quota 4 CPU / 8Gi / 8 pods, `relais-batch` priority -500) was never created; actors run in an atespace. Carry the Destination's caps (CPU, RAM, slots) and t19's answer (wk-3 under quota at `relais-batch` priority) onto the atespace.

## Look at

- t02's Resolution (`t02-remote-launcher.md`), follow-up 3.
- t05 and t19.

## Answer looks like

The quota and priority objects on the atespace, applied and observed (a run over quota is refused or queued), or the reason the atespace cannot hold them.
