+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the coordinator reads an actor's denials with `kubectl logs` on the `atenet-egress` pod (`pods/log` get and `pods` get, list in `ate-system`), filtered by the actor's SAN; a gateway denial is a JSON line with `chain=denied` or an upstream-less 403, the actor source is verified for those lines, suspected for NXDOMAIN counts from the actor's own output, never Complete, and Unknown when the log cannot be read or the gateway pod was created after the run's start.

Measured 2026-12-19 on the homelab cluster with read-only `kubectl` as admin; no actor was started and nothing was written to the cluster. The one-actor read below is the log of an existing run, the an-t71 proof (homelab `scripts/substrate/bot-tokens/actor.sh`), whose own output names every attempt.

**Reading path.**

```
kubectl -n ate-system logs -l app=atenet-egress -c envoy --since-time=<run start, RFC 3339> --tail=-1
```

then keep the JSON lines whose `actor` is `spiffe://substrate-actor.local/worker-for-actor/<atespace>/<actor>`, and the `[egress]` lines whose `peer_san` is the same. The coordinator reads once when the run ends. The gateway is one replica today; `-l` also covers a second one.

- **`--tail=-1` is required.** With `-l`, `kubectl logs` defaults `--tail` to 10, even with `--since-time`, so without it each pod returns only its last 10 lines and earlier denials vanish with exit 0.
- **No line prefix.** Pass neither `--prefix` nor `--timestamps`: the parser reads no denial from a line that does not start with `{` or `[egress]`.
- **A failed read is not a log.** Pass stdout on only when `kubectl` exits 0.

(Corrected 2026-12-23, after t63. Measured that day since 2026-12-21: 10 lines without `--tail=-1`, 2158 with it, and none starting with `{` once `--prefix` was added.)

- **Grant.** A Role in `ate-system`: `pods` get, list and `pods/log` get, bound to the coordinator's identity (t12; the `relais/relais-coordinator` ServiceAccount does not exist yet, and `relais-primary` has no such right: `kubectl auth can-i get pods/log -n ate-system` answers no for it). It is not applied here, so the grant was not exercised.
- **What it grants, and its width.** RBAC cannot select pods by label, and a `resourceNames` rule would pin a pod name that changes at each rollout (this one is `atenet-egress-6d9f4565c7-pzg48`). So the Role reads the logs of all 12 pods of `ate-system` (api server, idp, controller, atelet, router, credential provider, postgres), not only the gateway. The gateway's own lines carry actor, destination, method, path, status and byte counts, and no header or body. I read no other pod's log, so what they print is unchecked. A narrower grant needs a small reader; that is follow-up 2.
- **Retention.** The log is the container's stdout: kubelet keeps 10Mi in up to 5 files (`containerLogMaxSize`, `containerLogMaxFiles`) and `kubectl logs` returns the current file. The gateway wrote 177 kB in 6 h (545 lines), so a run does not rotate it; a pod restart empties it (`restartCount` 0, pod created 2026-12-19T04:04Z), and so does a container restart, which the pod's creation time does not show (added 2026-12-23).
- **Loki: runs on the monitor cluster, and was down on 2026-12-23.** Homelab's `monitoring/loki` Service is an empty stub with no endpoints; that does not mean no Loki exists, as this Resolution first said (corrected 2026-12-23, after t63). Alloy on every homelab node ships pod logs to the monitor cluster's Loki, one tenant per cluster (homelab ADR-0019). t63 found `loki-0` crash-looping on a full disk, and found the query wider than the Role: any reader who sends the tenant header reads every homelab pod. Whether Loki holds the gateway log past a restart is not tried.

**What a denial looks like in this log.** Two forms, both JSON, and neither is the `[egress] ... code=403` line t46 recorded (none of the 545 lines carries `code=403`; every `[egress]` line says `code=200`, including the ones whose connection was then reset):

| Case (an-t71 attempt) | JSON line | Paired `[egress]` line |
| --- | --- | --- |
| TLS to an address no rule names (`kube-ip`, `public-ip`) | `chain":"denied"`, `leg":"clienthello"`, `destination`, `sni`, `details":"filter_chain_not_found"`, `flags":"NR"` | `code=200 flags=UC` |
| Plain HTTP to such an address (`vault-ip`) | `status":403`, `upstream":null`, `details":""`, `bytes_sent":13`, `authority` | `code=200 flags=-` |
| A name that is not allowed (`kube`, `vault`, `public`) | none | none |

Not denials, though they look like one: `status":403` with `details":"via_upstream"` and an `upstream` address is the service's own answer (Forgejo refusing the actor's token); `status":0` with `downstream_remote_disconnect` is the actor hanging up. A parser that counts every `403` or every `flags` other than `-` over-reports.

**The read for one actor** (`probe/an-t71-proof-1797653808034f`, gateway log since its start; six attempts, three lines):

```
{"actor":"spiffe://substrate-actor.local/worker-for-actor/probe/an-t71-proof-1797653808034f","chain":"denied","destination":"10.96.0.1:443","details":"filter_chain_not_found","flags":"NR","leg":"clienthello","sni":"kubernetes.default.svc.cluster.local","time":"2026-12-19T04:17:21.402Z"}
{"actor":"spiffe://substrate-actor.local/worker-for-actor/probe/an-t71-proof-1797653808034f","authority":"vault-http.vault.svc.cluster.local:8200","bytes_sent":13,"details":"","flags":"-","method":"GET","path":"/v1/secret/data/merge-bot","status":403,"upstream":null,"time":"2026-12-19T04:17:21.520Z"}
{"actor":"spiffe://substrate-actor.local/worker-for-actor/probe/an-t71-proof-1797653808034f","chain":"denied","destination":"51.255.47.35:443","details":"filter_chain_not_found","flags":"NR","leg":"clienthello","sni":"git.daddyshome.fr","time":"2026-12-19T04:17:21.577Z"}
```

The actor's own output for the same run, `MARK reach sa-token=absent kube=6/000 kube-ip=35/000 vault=6/000 vault-ip=0/403 public=6/000 public-ip=35/000`, has six refusals: the three `-ip` attempts are the three lines above, and the three name attempts (`kube`, `vault`, `public`, curl exit 6, no host) left nothing in the log. That is the gap: half of this actor's denials are visible only in its own output. The gateway also logged this actor's allowed calls (Forgejo answers of 403 and 405 from upstream, which the table excludes).

**Coverage rule for an actor's denials** (t10's `Coverage`; the report keeps one actor-sourced list):

- **Verified:** each gateway-denied line for the actor's SAN in the run window (the first two table rows). Each carries the destination and the time.
- **Suspected:** NXDOMAIN counts, taken from the actor's own output (`Could not resolve host`, curl exit 6). Only the actor's text shows them, so they are never verified, as in t10's old model for non-network lines.
- **Incomplete, at best:** with the log read and reaching back to the run's start, coverage is Incomplete, never Complete, because a denied name leaves no line. An empty verified list is therefore not "clean" for an actor, as t10 already said for any non-Complete coverage.
- **Unknown:** the read fails or is forbidden; the pod's creation time is later than the run's start (a new pod lost the beginning; a container restart or a rotation does the same and is not detected, corrected 2026-12-23); or the log holds no line at all for the actor's SAN while the actor's own output shows an allowed call (the gateway never saw it, so the SAN or the pod read is wrong).

`Coverage` itself does not change; the actor source feeds it and the worker-pod Hubble source (t10) stays for the pod's own traffic.

**Gap, not tested:** the SAN in a line proves the actor, not the run; a run that reuses an actor name (the probe names embed a timestamp) must bound the read by `--since-time`. A non-HTTP protocol and a rule written too wide (t46's gap) were not tried here either. The Role was not applied, so a read as the coordinator is unproven.

Follow-ups for the fold:

1. relais (t10's build): an actor denial source that parses these two JSON forms (and accepts t46's `code=403` form if a gateway build prints it), with the Unknown conditions above; a test over the three lines quoted here.
2. homelab: the Role and RoleBinding in `ate-system` for the coordinator's identity, once t02 names it; or a narrower path (a reader that returns one actor's lines), if reading all 12 pods' logs is not accepted. A Loki query is not a narrower grant (see "Loki" above).
3. Probe a denied name, a non-HTTP port and a wide rule through a throwaway actor, to close the gap above and t46's.
4. Notes line (t46's, for the fold): the gateway log's denial form is the JSON `chain=denied` / upstream-less 403, not an `[egress] code=403` line.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t51-actor-denials-from-gateway-log.md
