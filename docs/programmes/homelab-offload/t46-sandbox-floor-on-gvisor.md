+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["homelab"]
+++
# The t09 floor and t10 denial signals hold in a gVisor actor

## Question

Actors run on gVisor, so the map's Notes line "no gVisor or Kata" is stale. Check t09's floor (PSA restricted, non-root, no token automount, no secrets or hostPath, world, vault and the apiserver denied) against an actor, and whether t10's denial signals (Hubble drops) can be read per actor.

## Look at

- t02's Resolution (`t02-remote-launcher.md`), follow-up 4.
- t09 and t10.

## Answer looks like

Per floor item, held or not in an actor, how a denial shows per actor, and the corrected Notes line.

## Resolution

gist: in a gVisor actor, the floor is held by the actor's own sandbox and the egress gateway rather than by PSA, and the egress deny is an allowlist stronger than t09's; denials show as NXDOMAIN, a gateway 403 or a reset in the gateway log (peer SAN carries the actor name), never as a Hubble drop, so t10's signal does not read per actor.

Measured 2026-12-19 on the homelab cluster (read-only `kubectl`, `hubble observe` in the cilium agent, and one throwaway actor from the `scripts/substrate/probe/` image in a scratch atespace, since deleted). The probe ran with no egress policy, then with a policy allowing only `cliproxy.cliproxy.svc.cluster.local:8317`.

| t09 floor item | In an actor | Evidence |
| --- | --- | --- |
| PSA `restricted` | **Not held, and not applicable.** The worker pods that host actors run in `substrate-workers`, PSA `privileged` (enforce, warn, audit), as root, seccomp and AppArmor Unconfined, caps `NET_ADMIN SYS_ADMIN SETUID SETGID DAC_OVERRIDE FOWNER CHOWN NET_RAW SETFCAP`, `hostPath /var/lib/ate`. The actor is isolated by gVisor inside it | `kubectl get pod -n substrate-workers`, namespace labels |
| non-root | **Not held:** the actor's process is `uid=0` (the template can set no user; an image `USER` was not tested). Root in gVisor's sentry, kernel `4.19.0-gvisor`, with `CapEff 0x20000420`, `NoNewPrivs 0`, `Seccomp 0` | probe |
| `allowPrivilegeEscalation: false`, caps dropped, RuntimeDefault seccomp | **Not held as Kubernetes settings**; replaced by the sandbox boundary (gVisor's own syscall filter) | probe |
| no token automount | **Held:** no `/var/run/secrets/kubernetes.io/serviceaccount`, no `KUBERNETES_*` env | probe |
| no secrets mounted | **Held:** mounts are overlay, dev, sys, tmp, proc, devpts, shm only; the model key is injected at the gateway (`replaceHeaders`), the actor holds none. The worker pod itself mounts a projected SA token, which the actor cannot see | probe, an-t39 |
| no hostPath | **Held for the actor:** `/var/lib/ate` and `/host` do not exist in it. The worker pod has a hostPath, outside the actor | probe, pod spec |
| `world` denied | **Held, stronger:** with no policy no name resolves and an IP gets a reset; with a policy, `1.1.1.1` and `example.com` fail (403 at the gateway, NXDOMAIN) | probe, atenet-egress log |
| vault denied | **Held:** NXDOMAIN under both policies; the worker pods' Cilium policy also denies the `vault`, `postgres`, `rook-ceph` namespaces | probe, `workers/cilium-policy.yaml` |
| apiserver denied | **Held:** NXDOMAIN for `kubernetes.default.svc`, and the VIP `192.168.1.65:6443` gets a 403 at the gateway; the worker policy adds `egressDeny kube-apiserver` | probe, egress log |
| other in-cluster services reachable (t09's "real floor") | **Not held, better:** `forgejo-http`, `litellm` did not resolve; only hosts a per-actor EgressPolicy names resolve. A node address (`192.168.1.43:5000`) answered 403 | probe |

So the floor's goals hold for an actor, by different means. The t09 text as written (PSA, non-root, dropped caps) cannot be asserted of an actor and is not what protects it. The floor an actor gets is: gVisor, no SA token, no secrets or hostPath in its filesystem, and an egress allowlist of EgressPolicy rules enforced at `atenet-egress`, default-deny for names and addresses alike. What the loop (t11) may widen is the per-actor EgressPolicy and the atespace's credential grants (`credprovider/namespace-policy.yaml`); both must be inside the floor: no rule for `vault`, the apiserver, `world`, or a wildcard host. The worker pod's own settings are Substrate's, not relais's, and are out of reach of the loop.

**Gap, not tested:** the egress gateway decides by hostname and port for HTTP rules; non-HTTP traffic and a rule written too wide were not tried. The probe ran at the Substrate v1.0.1 install on 2026-12-19.

**t10's Hubble signal, per actor: no.**

- Actors share their worker pod's IP and identity. Hubble sees `substrate-workers/gvisor-... -> ate-system/atenet-egress:443 FORWARDED` and nothing else for the probe: **zero DROPPED flows** while the actor made nine denied attempts a round. A denial the gateway issues is not a network policy drop, so `hubble observe --verdict DROPPED` for the pod is empty and cannot be mistaken for "clean" per actor.
- The per-actor signal that exists is `atenet-egress`'s access log: `authority=<host:port> peer_san=spiffe://substrate-actor.local/worker-for-actor/<atespace>/<actor> code=403`. It names the actor and the denied destination, and was seen for every denied IP in the probe. A name that is not allowed never reaches it (the actor's DNS returns NXDOMAIN), so a denied name leaves no log line at all: coverage is incomplete for names.
- How a denial looks to the worker: NXDOMAIN (`Could not resolve host`), an HTTP 403 with a 13-byte body, or `Connection reset by peer` (a raw IP before any policy exists), not a timeout.
- Tetragon runs on the host and sees the worker's `runsc` process, not the actor's syscalls (suspected, not measured here).

So t10's `Coverage` model needs an actor source: **verified** = `atenet-egress` 403 lines for the actor's SAN; **suspected** = NXDOMAIN counts, which only the actor's own output shows; **Unknown** when the gateway log is unreadable. The gateway log was read through `kubectl logs` on `ate-system/atenet-egress`, which the laptop's relais role would need to read, and is in-memory-bounded; no Loki query was tried.

**Corrected Notes line** (for the fold, which writes the map): replace "no gVisor or Kata for the gate pods (actors run on gVisor, t46)" with "gate pods run on plain containerd with no gVisor or Kata; actors run on gVisor in `substrate-workers` (PSA privileged, root, as Substrate installs it), where the floor is the egress gateway's allowlist and the actor's lack of token, secrets and hostPath, and denials read from `atenet-egress`'s log, not Hubble (t46)".

Follow-ups for the fold: (1) t11 and t09: restate the floor for actors as above, and have the loop only narrow EgressPolicy rules and credential grants; (2) t10: add the gateway log as the actor denial source, with a way for the coordinator to read it per actor; (3) check whether an image `USER` makes the actor process non-root and whether the gateway holds against a non-HTTP or wide rule.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t46-sandbox-floor-on-gvisor.md
