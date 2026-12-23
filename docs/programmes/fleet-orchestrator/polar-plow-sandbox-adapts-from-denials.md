+++
type = "grilling"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais", "homelab"]
+++
# How the sandbox policy adapts from denials by itself

Moved from homelab-offload t11 on 2026-12-23, when that programme wound down. In this ticket a bare `tNN` other than its own id means a homelab-offload ticket (`../homelab-offload/`), not one of this map's.

## Question

The old loop was manual (#164, #170: people edited rules after reading denials). Settle the mechanism, the rollback and the evidence threshold. The Resolution is a new decision record modelled on ADR-0003 (`learning.automatic-promotion`): a granted envelope, automatic rollback, anti-flap, and it never edits the floor that t09 sets.

## Update 2026-11-11

- t10's signal (Hubble DROPPED flows under default-deny egress) is only real
  where egress is enforced. The clusterwide `dns-visibility` policy allowed
  everything until the egress-enforcement programme (homelab repo) began
  enforcing namespaces one by one on 2026-11-11. `amont-gates` is cleared but
  not enforced yet. Until it is, the loop would read no denials.
- t26 item 3 amended t09's floor: detached pods may reach the apiserver.
- t46 (2026-12-19): in an actor the floor is the egress gateway's allowlist plus no token, secrets or hostPath, not PSA, non-root or dropped caps (the worker pod is Substrate's and out of reach). The loop may only narrow a per-actor EgressPolicy rule or a credential grant, never add one for `vault`, the apiserver, `world` or a wildcard host. Its denial signal for an actor is the gateway log (t51), not Hubble.
- The loop is premature until a worker runs remotely at all (t02).

## Look at

- t09's Resolution and t26 item 3.
- t10's Resolution.
- t46's Resolution (`t46-sandbox-floor-on-gvisor.md`), the floor in an actor.
- The egress-enforcement programme in the homelab repository, tickets for
  `amont-gates`.
- decisions ADR-0003.

## Answer looks like

The mechanism (what is observed, what may change, who approves), the evidence
threshold, the rollback rule, the anti-flap rule, and the line that proves the
floor is never edited. The decision record is linked from the Resolution.
