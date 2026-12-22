+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["homelab"]
+++
# Probe a denied name, a non-HTTP port and a wide rule through a throwaway actor

## Question

t51 left a gap: a denied name leaves no gateway line, so an actor's verified
list cannot show it, and a non-HTTP protocol and a rule written too wide were
not tried. t46's gap is the same question for the allowlist itself.

Start a throwaway actor, drive a denied name, a non-HTTP port and a rule
written too wide through the gateway, then read the gateway log and the
actor's own output for each.

## Look at

- t51's Resolution, "Gap, not tested", and t46's Resolution.

## Answer looks like

For each of the three probes: the actor's own output, the gateway log lines
for its SAN in the run window, and whether the gateway log shows a line.
Settle whether the NXDOMAIN gap holds for every denied name, and whether a
wide rule is visible in the log.

## Resolution

gist: a name the actor's policy does not allow is NXDOMAIN and leaves no line in any gateway or worker log, so only the actor's output shows it; a non-HTTP attempt over TCP always leaves a line, in two forms relais does not count yet, while UDP and ICMP leave none; a wide rule is not visible as such, and its successful HTTP and HTTPS calls show only an IP and port, so width is checked on the EgressPolicy, not in the log.

Measured 2026-12-22 on the homelab cluster, Substrate v1.1.0, five throwaway actors in a scratch atespace `t64-probe` (`alpine/curl`, the `scripts/substrate/probe/` image), all deleted with their policies, templates and atespace. Every request was an unauthenticated GET or a few raw bytes; no policy injected a credential. Policies:

- **narrow**: `http` `cliproxy.cliproxy.svc.cluster.local:8317` only.
- **wide-passthrough**: `http` `*` on six ports, `tlsPassthrough` `*` on all ports.
- **wide-https**: `http` `*` on all ports, `https` `*` on 443.

The API refuses `*` on all ports in two rules of different protocols (`ties with egress_policy.rules[0]`), but accepts each policy above. The log was read as t51 says, `kubectl -n ate-system logs -l app=atenet-egress -c envoy --since-time=<start>`, then filtered by the actor's SAN. "`[egress]` line" is the text line of the CONNECT tunnel: it carries only the IP and port dialed, and says `code=200` in every case below, refused or not.

### Probe 1: a denied name (narrow)

| Attempt | Actor's output | Gateway log |
| --- | --- | --- |
| Vault, apiserver, Forgejo, `example.com` (http and https), a name that does not exist, a child of the allowed name | curl exit 6, no HTTP code | **no line** |
| `nslookup` of `example.com`, A and TXT | `server can't find example.com: NXDOMAIN` | **no line** |
| The Vault name pinned to its IP (`--resolve`) | HTTP 403 | JSON `status":403`, `authority":"vault-http.vault.svc.cluster.local:8200"`, `upstream":null` |
| The apiserver name pinned to its IP | curl exit 35 | JSON `chain":"denied"`, `sni":"kubernetes.default.svc.cluster.local"` |
| The allowed name on port 9999 | HTTP 403 | JSON `status":403`, `authority":"cliproxy.cliproxy.svc.cluster.local:9999"` |
| The short name `cliproxy.cliproxy:8317` | HTTP 403 | JSON `status":403`, `authority":"cliproxy.cliproxy:8317"` |
| The same short name with a trailing dot | curl exit 6 | **no line** |

**The gap holds for every denied name that has to be resolved.** The actor's DNS relay answers before any tunnel opens. The denied names were also searched for in the logs of every pod of `ate-system` (the gateway's sidecar included) and `substrate-workers`: the only hits were the probe's own script, logged with its template. Upstream documents it: "Nothing logs the denied name" (`docs/guides/egress-traffic.md`).

A denied name leaves a line only when the actor gets an address another way: it already holds the IP, the name is allowed but the port is not, or the resolver's search list (`svc.cluster.local`, `ndots:5`) completes a short name into an allowed one, whose `Host` then matches no rule.

### Probe 2: a non-HTTP port

The same result under narrow and wide-passthrough, so a wide rule does not open non-HTTP traffic.

| Attempt | Actor's output | Gateway log |
| --- | --- | --- |
| Raw text or a Redis `PING` to the allowed `cliproxy:8317`; an SSH banner sent first to `forgejo-ssh:22` | `HTTP/1.1 400 Bad Request` | JSON `status":400`, `details":"http1.codec_error"`, `flags":"DPE"`, **`authority":null`**; the port is only on the `[egress]` line beside it |
| `forgejo-ssh:22` and `1.1.1.1:53` over TCP, waiting for the server to speak | connection closed, no data | JSON `leg":"clienthello"`, **`chain":null`**, `flags":"NR"`, `destination":"10.111.133.163:22"` |
| The same bytes, but the client closes at once | no data | `[egress]` lines only, no JSON line (6 of 6 attempts, over the three policies) |
| UDP to `1.1.1.1` ports 53 and 123, ICMP to `1.1.1.1` | timeout, `punt!`, 100% loss | **no line** (blocked in the worker, before the gateway) |

`relais::actor_denials` counts neither JSON form: it wants `chain":"denied"` or a 403. It would report these refusals as nothing.

### Probe 3: a rule written too wide

| Attempt | Actor's output | Gateway log |
| --- | --- | --- |
| `http://example.com/` | 200 | `[egress]` lines with `104.20.23.154:80`; no JSON line, so **no hostname** |
| `https://example.com/`, wide-https | 200 | `[egress]` lines with the IP; no JSON line, **no hostname** |
| `https://example.com/`, wide-passthrough | 200 | JSON `leg":"passthrough"`, `sni":"example.com"` |
| Forgejo, 30 GETs from each actor | 30 of 30 are 200 | two `[egress]` lines per call; **0 JSON lines for 60 calls** |
| Vault `/v1/sys/health` | 200 or 429, both Vault's own answer | the 429s as `status":429`, `details":"via_upstream"`; the 200 has no JSON line |
| Apiserver `/version`, wide-passthrough | **401, the apiserver's own answer** | JSON `leg":"passthrough"`, `sni":"kubernetes.default.svc.cluster.local"` |
| Apiserver `/version`, wide-https | 503 | JSON `leg":"mitm"`, `flags":"UF"`, the origin's TLS alert: the gateway dialed it |

**A wide rule is not visible in the log.** No line names the rule or its width, and nothing marks a call as one a narrower rule would have refused. What shows depends on the outcome and the rule type, because the gateway writes a JSON line for a request only when it fails (status 400 or more, or a response flag), plus a 1% sample of the rest (`access_log.sample`):

- `tlsPassthrough`: every connection, with its SNI.
- `http` and `https`: failures name the host; a success leaves only the IP and port on the `[egress]` line.

So the log can hint at a wide rule (an `[egress]` address that is none of the policy's hosts) but cannot prove a narrow one. The check that answers it is the policy itself, `kubectl ate get egress-policy <actor> -a <atespace> -o yaml`, read before the actor is deleted.

### What this corrects

- **t46, "vault denied" and "apiserver denied".** The worker's Cilium `egressDeny` is not a second barrier: `atenet-egress` makes the connection from `ate-system`, which has no egress policy. The EgressPolicy is the only barrier. homelab's t145 (follow-ups map) found this for Vault on 2026-12-20; here the apiserver answered too.
- **homelab t145, "TLS stays denied" under a wide rule.** True of an `http` rule only. A wide `tlsPassthrough` or `https` rule carries TLS to `example.com`, and to the apiserver as above.
- **t51's coverage rule stands** (never Complete), with one more reason: UDP, ICMP and a non-HTTP client that closes at once leave no denial line either.

**Not tested:** `*.<domain>` patterns; loopback and metadata addresses under `*` (the gateway's config blocks them); full logging (`access_log.min_status=0`), since the gateway is shared. The wide-https calls used `curl -k`, so whether an actor trusts the gateway's CA was not checked.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t64-probe-denied-name-and-wide-rule.md
