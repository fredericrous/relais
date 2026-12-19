+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: an atespace holds no quota (a Substrate API object, no Kubernetes one), so the Destination's caps and `relais-batch` priority sit on a dedicated `relais` WorkerPool: 2 workers x 2 CPU / 4Gi on wk-3 at priority -500, under a scoped ResourceQuota (8 pods, 4 CPU, 8Gi); a third actor is refused (homelab #2236).

- **What carries the caps.** An actor books cpu and memory of one worker, and an ActorTemplate's `workerSelector` picks workers by their pool's labels. So `PriorityClass relais-batch` (-500, Never), the pool `relais` (label `workload: relais`, `nodeSelector` wk-3, limits 2 CPU / 4Gi) and a `ResourceQuota` scoped to `relais-batch` live in `substrate-workers`; `scripts/substrate/ticket-launch/launch.sh` sets `workerSelector workload=relais`. The `gvisor` pool and other atespaces are unchanged.
- **Observed live (2026-12-19).** Workers `relais-*` run on talos-wk-3-gpu at priority `relais-batch`/-500; the quota reads `pods 2/8, limits.cpu 4/4, limits.memory 8Gi/8Gi`; raising replicas to 3 gave `FailedCreate ... exceeded quota: relais-batch`; with two 3Gi actors resumed (one per worker), the third resume answered `ResourceExhausted: no worker has room for the actor`, so over-cap is refused, not queued.
- **Limits.** The cap binds the pool, not an atespace: any actor whose template selects `workload=relais` shares it. The launcher sets the selector; a template without it lands on `gvisor`, uncapped. The worker's 2 CPU limit advertises 2000m, so a worker holds one 2-CPU actor or two 1-CPU ones. Flux's `agent-substrate-workers` was blocked behind a pre-existing unready `atenet-router` (503 dataplane health), so the objects were applied by hand once from the merged manifests; Flux converges to the same.
- **Follow-up.** `atenet-router` has been unready since 2026-12-16 and blocks the whole agent-substrate Kustomization chain.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t45-caps-on-the-atespace.md
