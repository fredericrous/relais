+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais", "homelab"]
+++
# An actor's denials are read from the egress gateway log

## Question

t46 measured that Hubble cannot show a denial per actor: actors share their worker pod's identity, so it sees `worker -> atenet-egress:443 FORWARDED` and no drop. The per-actor signal is `atenet-egress`'s access log, where a denied IP is a `code=403` line with `peer_san=spiffe://substrate-actor.local/worker-for-actor/<atespace>/<actor>` and the denied `authority`. A denied name is NXDOMAIN and leaves no line. Give t10's `Coverage` model an actor source: **verified** for the actor's 403 lines, **suspected** for NXDOMAIN counts (only the actor's own output shows them), **Unknown** when the log is unreadable. Settle how the coordinator reads that log per actor (the log is in-memory bounded; the laptop's relais role would need `logs` on `ate-system/atenet-egress`; whether Loki holds it was not tried), and what it grants.

## Look at

- t46's Resolution (`t46-sandbox-floor-on-gvisor.md`), "t10's Hubble signal, per actor" and follow-up 2.
- t10's Resolution and `Coverage` in the denial report.
- `docs/programmes/homelab-offload/t12-laptop-cluster-path.md` for the coordinator's role.

## Answer looks like

The reading path (command or query, the RBAC or Loki grant it needs), the coverage rule for actor denials, and a read of the log for one actor that shows a denied IP and the gap for a denied name.
