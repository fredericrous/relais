+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greengate"]
+++
# A greengate land collects its own cluster gate result

## Question

Filed from the amont inbox (2026-11-25, session aa9f7e4c). During a greengate 5.0.0 land in greenrack, `pre-push-registry` (executor `cluster`) was submitted to the cluster on every land, `cluster collect` found 0 pending, and land refused with `evidence-missing` each time. Running `greengate run --stamp pre-push-registry` in the cluster, which stamped it, got the land through. Should land wait for its own cluster result, or collect it, before it judges the evidence?

## Look at

- amont `crates/` land pre-stage and `cluster collect` (the `executor = "cluster"` path).
- amont ADR-0022's `hooks.gates-before-connection` (land's pre-stage).

## Answer looks like

A failing test of a land that owes a cluster gate, the fix that makes land collect or wait for its own submission, and the greenrack land reproduced green.

## Resolution

2026-11-28: the cause was land's pre-stage, not collect. Land runs
`rehearse --wait` with `GREENGATE_LAND_PRESTAGE`, and that worker asks
`Plan::detach` with `Ask::Setting`. With `greengate.rehearse.cluster true`
(greenrack sets it), the gate went to a detached Argo Workflow (ADR-0017),
the rehearsal exited 0 ("every gate left to rehearse went to the
cluster"), and land pushed at once. The push collected nothing, because
the Workflow had not finished, so it refused `evidence-missing` on every
land. The same skip happened with the key off when an earlier rehearsal
had left a Workflow running for the tree (`riding`). ADR-0017 scopes the
key to the post-commit rehearsal, and ADR-0022 expects the pre-stage to
leave evidence.

Fix (greengate #561, merged as 5e67b7e2): for `Origin::Prestage` the worker
hands nothing to the detached lane. Its snapshot runs every gate, and a
cluster gate runs on the Job lane (ADR-0016), which waits for the pass.
Two tests in `detached_cluster.rs` cover the machine-key case and the
Workflow-already-running case. Both were red on origin/main: the first
submitted `greengate-rh-…`, the second made 0 Job creates. Both are green
with the fix, and land's push reuses the pass (`not repeating it here`).
The CHANGELOG and `docs/configuration.md` say so.

Not done here: the greenrack land reproduced green. It needs a greengate
release carrying #561 installed on this Mac, so it is filed as f49.
