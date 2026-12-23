+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["homelab"]
+++
# Probe the wildcard forms t64 did not try, and whether actors trust the gateway CA

Moved from homelab-offload t67 on 2026-12-23, when that programme wound down. In this ticket a bare `tNN` other than its own id means a homelab-offload ticket (`../homelab-offload/`), not one of this map's.

## Question

t64 (PR 1281, 2026-12-22) left four forms untested. Each one changes what a
wide EgressPolicy rule lets through, or whether a wide `https` call is
checked at all:

- `*.<domain>` host patterns, which t64 did not use;
- loopback and metadata addresses under a `*` rule (the gateway's config is
  said to block them; t64 did not confirm it);
- full logging (`access_log.min_status=0`), which would show the allowed calls
  that t64 could see only as `[egress]` lines. The gateway is shared: turn it
  on for the probe only and restore the setting before the ticket closes;
- whether an actor trusts the gateway's CA. t64's wide-https calls used
  `curl -k`, so that was not checked.

Probe each one on a throwaway actor, as t64 did, and record the result.

## Look at

- t64's Resolution, "Not tested", and its probe method: five throwaway actors
  in a scratch atespace, policies deleted afterwards, no credential injected.
- `scripts/substrate/probe/` (the probe image).
- The gateway's config for the blocked addresses (`atenet-egress` in
  `ate-system`).

## Answer looks like

For each of the four forms: the actor's output, the gateway log lines for its
SAN in the run window, and whether the form is refused, allowed, or logged.
For the CA item, whether an actor without `-k` completes a TLS call through
the gateway. The probe policies and atespace are deleted afterwards, and the
Resolution names the evidence for each item.

## Resolution

gist: `*.<domain>` allows one extra label and refuses the apex (a deeper name was refused over `http`, the only protocol tried); a `*` rule does not reach loopback or metadata addresses; full logging shows the allowed `http` and `https` calls with host, method and path; an actor completes a call through an `https` rule without `-k` only when its template mounts the trust bundle and the client is pointed at it.

Measured 2026-12-23 on the homelab cluster, Substrate v1.1.0, four throwaway actors (`alpine/curl`, the digest of `scripts/substrate/probe/`) in a scratch atespace `fo-probe`, one template with a `systemInfo` volume holding the `egress-mitm.ate.dev` and `system-roots.ate.dev` trust bundles. No policy injected a credential; every request was an unauthenticated GET. The actors, policies, template and atespace are deleted. Policies:

- **suffix**: `http` `*.cliproxy.svc.cluster.local:8317` and `*.example.com:80`, `https` `*.example.com:443`, `tlsPassthrough` `*.iana.org:443`.
- **depth**: `http` `*.svc.cluster.local:8317`.
- **wide-https**: `http` `*` on all ports, `https` `*` on 443.
- **wide-passthrough**: `http` `*` on six ports (15000 among them), `tlsPassthrough` `*` on all ports.

Each actor ran the same calls every 30 s or so. Every outcome was the same in all seven rounds. The gateway log was read with `kubectl -n ate-system logs -l app=atenet-egress -c envoy --since-time=2026-12-23T16:45:18Z --tail=-1` and split by the actor's SAN. Full logging was on from 16:47:49Z to 16:49:30Z (`POST /runtime_modify?access_log.min_status=0` through a port-forward to 15000). `GET /runtime` showed `entries: {}` before it, and again after the restore and after the probe. No other actor existed when the probe started.

### 1. `*.<domain>` patterns: one label allowed, the apex refused

| Call (policy) | Actor's output | Gateway log (JSON line for the SAN) |
| --- | --- | --- |
| `www.example.com`, http and https (suffix) | 200 | none by default |
| `cliproxy.cliproxy.svc.cluster.local:8317` (suffix) | 401, the service's own | `leg":"cleartext"`, `status":401`, `details":"via_upstream"` (400 or more is logged) |
| `www.iana.org` https (suffix) | 200 | `leg":"passthrough"`, `sni":"www.iana.org"` |
| `example.com`, `iana.org` by name (suffix) | curl exit 6 | none |
| `example.com` by `Host` to a pinned IP (suffix) | 403 `egress denied` | `leg":"cleartext"`, `authority":"example.com"`, `status":403`, `upstream":null` |
| `example.com`, `iana.org` https to a pinned IP (suffix) | curl exit 35 | `leg":"clienthello"`, `chain":"denied"`, the SNI |
| `a.b.example.com` by `Host` (suffix) | 403 `egress denied` | as for `example.com` |
| `cliproxy.cliproxy.svc.cluster.local:8317` under `*.svc.cluster.local` (depth): two labels before the suffix | curl exit 6; 403 by `Host` | none; `status":403` by `Host` |

### 2. Loopback and metadata under `*`: refused

| Call (wide-https and wide-passthrough) | Actor's output | Gateway log |
| --- | --- | --- |
| `127.0.0.1`, `169.254.169.254` dialled directly | curl exit 7 at once | none: the connection does not leave the actor or its worker |
| `Host` of `127.0.0.1:15000`, `localhost:15000`, `[::1]:15000`, `0.0.0.0:15000`, `169.254.169.254`, or a name resolving to one, sent to a public IP | 403 `egress gateway does not connect to loopback, link-local or metadata addresses` | `leg":"cleartext"`, `status":403`, `details":"dns_resolution_failure{address_denied}"`, `flags":"DF"` |
| By SNI over `https`, for `localtest.me` and `169.254.169.254.nip.io` (wide-https, 443) | 403, same body | `leg":"mitm"`, same status and details |
| The same two SNIs over `tlsPassthrough` (wide-passthrough) | curl exit 35 | `leg":"passthrough"`, the SNI, `flags":"UH"`, `upstream":null`, **no status and no details** |
| A name resolving to loopback, not pinned (`localtest.me`) | curl exit 7 | none: the actor dials its own loopback |

The gateway's admin port was never reached. Under **suffix** and **depth** the same calls get the policy's refusal first (403 `egress denied`, `chain":"denied"`). The list is `resolved_address_filter` in the `atenet-egress` ConfigMap.

`relais::actor_denials` counts the cleartext and mitm 403s (no upstream) and `chain":"denied"`. It counts nothing for the passthrough `UH` line.

### 3. Full logging: allowed calls become visible

With `access_log.min_status=0` every allowed `http` and `https` call has a JSON line with `authority`, `method`, `path` and `status`, for example wide-https `leg":"mitm"`, `authority":"example.com"`, `status":200`, `details":"via_upstream"`. In the default window the successful ones left only `[egress]` lines. `tlsPassthrough` lines are written either way, and denied names that fail to resolve still leave nothing. The lines carry every actor's request paths, so the setting is for a short probe only.

The `[egress]` lines say `code=200` for all four actors, refusals included. The only `code=403` lines (15) are under a UID SAN with no JSON name; by elimination this is the template's golden actor, which has no policy.

### 4. The gateway's CA: not trusted by default

The bundle was mounted at `/run/ate/egress-trust-bundle/trust-bundle.pem` (149 certificates). Under **wide-https**, to `https://example.com/`:

| Call, no `-k` | Actor's output |
| --- | --- |
| Image's own CA store | curl exit 60, `unable to get local issuer certificate` |
| `--cacert <bundle>` | 200 |
| `SSL_CERT_FILE=<bundle>` | 200 |

Under **wide-passthrough** the image's own store is enough: the certificate is the origin's. So an actor does not trust the gateway's CA by itself. Its template must mount the bundle and each client must be pointed at it (upstream `docs/guides/egress-trust-bundle.md` at v1.1.0). `scripts/substrate/relais-actor/actor-template.yaml` in homelab mounts none, so an `https` rule added to a relais actor's policy would fail its TLS calls.

**Not tested:** a deeper name over `https` or `tlsPassthrough`; IPv6 metadata addresses; a wildcard rule's DNS forwarding of a random label; clients other than curl.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/flat-oyster-probe-untested-wildcard-and-trust.md
