+++
type = "task"
mode = "afk"
status = "open"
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
