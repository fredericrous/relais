+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t07-where-it-runs", "t11-cluster-capacity-at-runtime", "t12-headless-onboarding-refusal", "t22-tick-starts-drives"]
repos = ["relais", "homelab"]
+++
# The orchestrator runs in a cluster pod for cluster sessions

## Question

Once agents-many-nodes an-t05 lands and t11 gives a capacity figure, run
the tick as a Deployment on the cluster that starts and watches cluster
sessions only, beside the laptop's.

## Look at

- t07 and t11's Resolutions; homelab agents-many-nodes an-t05 and
  homelab-offload t02 (pod launcher) and t16 (cluster liveness).

## Answer looks like

A merged homelab change and a live proof: a scratch programme's driver
started on the cluster, its death noticed and resumed there.
