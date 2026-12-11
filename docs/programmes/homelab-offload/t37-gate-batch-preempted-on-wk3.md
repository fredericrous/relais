+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["homelab"]
+++
# wk-3 preempts `gate-batch` gate pods for priority-less runner pods

## Question

During t33, wk-3 preempted the `gate-batch` measurement pod twice within an
hour in favour of `forgejo-runner-heavy` pods, which have no priority class,
when the node ran short of memory. A gate pod that runs for minutes can be
killed at any moment. Find why a pod with no priority class wins, and stop it
(priority classes, requests that match use, or keeping heavy runners off the
gate node).

## Look at

- `gate-batch` PriorityClass value and preemption policy; the cluster's
  default priority class; `forgejo-runner-heavy` requests and limits.
- wk-3's allocatable memory against what both kinds of pod request.

## Answer looks like

A merged homelab change with the cause named, and a note of whether a
`gate-batch` pod on wk-3 survived a `forgejo-runner-heavy` burst afterwards.

## Resolution

gist: wk-3 evicted `gate-batch` pods because the heavy runner pod has priority 0 and `gate-batch` is -500, so a new `ci-heavy` class at -700 stops it from evicting gate pods.

Cause, read from the cluster 2026-12-11: `gate-batch` is -500 with `preemptionPolicy: Never` (`gate-detached` -600, `expendable` -1000, default 0). `forgejo-runner-heavy` pods set no class, so they ran at 0 with `PreemptLowerPriority`, and an-t81 (the person, 2026-12-10) admitted them to wk-3 with a 9Gi request = limit: wk-3 has 64.9 GB allocatable and was 82% requested, so when 9Gi was not free the scheduler evicted the lower-priority gate pod. The scaledjob header named `gate-batch` as an intended victim. Nothing in the gate pod's own requests was wrong.

Change (homelab PR #1622): new PriorityClass `ci-heavy` (-700, `PreemptLowerPriority`) set on the heavy ScaledJob pod. It can evict only `expendable` pods (laya-train, media), and waits behind gate pods rather than killing them. Heavy runners stay admitted to wk-3, as the person decided. Trade-off, accepted in the plan: a running heavy build is now preemptible by a new priority-0 pod, and `backoffLimit: 0` loses it. wk-3 holds 208 priority-0 pods today.

Not verified live: no `gate-batch` pod on wk-3 has yet survived a heavy burst after the change (the change is deployed by Flux after the merge; there is no `Preempted` event in the cluster now to compare). The check is in the homelab plan's Observability: during one heavy build, no `Preempted` event on a `gate-batch` pod, and any `Preempted` event on a `ci-heavy` pod is a lost build.
