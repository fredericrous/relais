+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["homelab", "relais-fabric"]
+++
# The homelab tick has an operator identity on the primary

## Question

The homelab tick writes its node heartbeat, its day spend and the shared kill
switch on the primary; those calls need an operator identity, not a task
principal. homelab an-t152 grants only task principals, and no ticket grants
the tick an operator identity. Give the homelab tick one (the identity, how it
reaches the tick's pod, and the primary's acceptance of it), so homey-quill and
icy-deer can switch the homelab node to `shared_state = "external"`. Settle it
before any node switches.

Filed by the fold of svelte-flock (its leftovers, 2026-12-26).

## Look at

- svelte-flock's Resolution; relais-fabric `crates/primary/src/lib.rs` (who may
  call the fleet-row, heartbeat, day-spend and switch calls).
- homelab an-t151 (the Mac's operator door) and an-t152 (task principals).

## Answer looks like

From the homelab tick's pod, an authenticated heartbeat, day-spend write and
switch read against the deployed primary succeed, and the same calls with a
task principal are refused.

## Resolution

gist: the homelab tick is the operator `system:serviceaccount:relais:relais-tick`, a pod-bound projected token (audience `relais-primary`); the primary accepts it, and a task principal is still refused.

decided-by: agent (ADR-0080); plan `docs/plans/2026-12-26-homelab-tick-operator-identity.md`.

- **Identity**: ServiceAccount `relais-tick` in namespace `relais`
  (`automountServiceAccountToken: false`), a row of the primary's `operator`
  table (`apps/relais-primary/operators.txt`).
- **How it reaches the tick's pod** (settings for zigzag-horse): mount one
  projected ServiceAccount token, audience `relais-primary`,
  `expirationSeconds: 86400`, and set
  `RELAIS_PRIMARY_URL=http://relais-primary.relais-primary.svc:8080/v1` and
  `RELAIS_PRIMARY_TOKEN_FILE=<the token's path>`. The client re-reads the file
  only at start; the tick must run one relais process per pass (a process must
  end within about 4.8 h of its token).
- **The primary's acceptance** (relais-fabric #23, image `main-800ec77`,
  release `v0.124.0+fabric.3`): a bearer token that TokenReview authenticates
  with the audience and a pod binding, whose user is `system:serviceaccount:`
  and a row of `operator`, is `Principal::Operator`. Unbound is 401; a client
  certificate with such a subject is 403. Deployed in homelab PR #2564.
- **Live check** (2026-12-27, `scripts/relais-primary/tick-identity-check.sh`
  in homelab, after the rollout, exit 0): tick `beat_node`, `record_day_spend`,
  `fleet_control` 200; `swap_fleet_control` 200 `control_conflict` (writes
  nothing); another ServiceAccount (`relais/default`) 4 x 401; a task
  principal with a live grant 4 x 403; persisted sentinel beat and spend read
  back inert; the Mac's 8081 door `fleet_control` 200. No pod, grant or row
  left.
- **Revocation**: remove the line from `operators.txt`, then
  `DELETE FROM operator WHERE subject = 'system:serviceaccount:relais:relais-tick';`.
- The tick pod is a full operator: its `claude -p` children can read the
  token file unless zigzag-horse restricts it (carried to zigzag-horse).

