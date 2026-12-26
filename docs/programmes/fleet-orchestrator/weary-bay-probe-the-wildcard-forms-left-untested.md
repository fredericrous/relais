+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["homelab"]
+++
# Probe the wildcard forms left untested

## Question

flat-oyster (closed 2026-12-23) left four forms of the wildcard egress
probe untested. Each one changes what a wide `EgressPolicy` rule lets
through, or whether a wide `https` call is checked:

- a deeper name (two or more labels before the suffix) over `https` or
  `tlsPassthrough`;
- IPv6 metadata addresses under a `*` rule;
- clients other than curl;
- a wildcard rule's DNS forwarding of a random label.

Probe each on a throwaway actor, as flat-oyster did, and record the result.

## Look at

- flat-oyster's Resolution, the "Not tested" line and its probe method: four
  throwaway actors in a scratch atespace, one template with a `systemInfo`
  volume holding the trust bundles (any client that verifies TLS must be
  pointed at it for the `https` path), policies deleted afterwards, no credential injected.
- homelab `scripts/substrate/probe/` (the probe image).
- The gateway's config for the blocked addresses (`atenet-egress` in
  `ate-system`).

## Answer looks like

For each form: the actor's output, the gateway log lines for its SAN in the
run window, and whether the form is refused, allowed, or logged. Full logging,
if turned on, is restored before the ticket closes. The probe actors, policies,
template and atespace are deleted afterwards. The Resolution names the evidence.

## Resolution

gist: a `*.<domain>` rule refuses a deeper name over `https` and `tlsPassthrough`; the gateway refuses IPv6 metadata and loopback literals, and IPv6 names do not resolve on this cluster; other clients are checked like curl; a matched random label leaves the cluster as a DNS query (A, TXT and NULL tried), so a `*` rule is a DNS channel out.

Measured 2026-12-26 on the homelab cluster, Substrate v1.1.0, throwaway actors in a scratch atespace `wb-probe`: four running a Python probe in the relais actor image (`sha256:243a4c7b…`, for its curl, python, node, git and openssl), and two more (`v6-wide-https`, `v6-wide-pass`) for the IPv6 names. The templates mounted the `egress-mitm.ate.dev` and `system-roots.ate.dev` bundles. No policy injected a credential. The four main actors are named `wb-` plus their policy's name (`wb-deep-https`). Policies:

- **deep-https**: `https` `*.example.com`, `*.github.io`, `*.203-0-113-77.nip.io` on 443; `http` `*.example.com:80`.
- **deep-pass**: `tlsPassthrough` the same three patterns on 443.
- **wide-https**: `http` `*` on all ports, `https` `*` on 443.
- **wide-pass**: `http` `*` on 80, 8080, 15000, `tlsPassthrough` `*` on all ports.

Full logging was on from 17:54:34Z to 17:57:04Z (`access_log.min_status=0` through a port-forward to 15000). `GET /runtime` showed `entries: {}` before, after the restore, and after the cleanup at 18:03:55Z. Gateway lines below are the `atenet-egress` JSON lines for the actor's SAN, `…/worker-for-actor/wb-probe/<actor>`, from 17:54:21Z. The IPv6-name actors ran after full logging was off (from about 18:00Z). Each call had the same outcome in the two rounds compared. The actors, their policies, the templates and the atespace are deleted.

### 1. Deeper names over `https` and `tlsPassthrough`: refused

| Call (deep-https and deep-pass, same result) | Actor's output | Gateway log |
| --- | --- | --- |
| `www.example.com`, `octocat.github.io` (one label) | 404, the origin's | `leg":"mitm"` with `status`, or `leg":"passthrough"` |
| `a.b.example.com`, `a.b.c.example.com`, `a.b.github.io` by name | curl exit 6 | none |
| The same names by SNI to a pinned IP | TLS closed in the handshake | `leg":"clienthello"`, `chain":"denied"`, `details":"filter_chain_not_found"`, the SNI |
| SNI `www.example.com`, `Host: a.b.example.com` (`https`) | 403 `egress denied` | `leg":"mitm"`, `authority":"a.b.example.com"`, `status":403`, `upstream":null` |
| The same over `tlsPassthrough` | 403 from the origin | passthrough: the gateway does not see the `Host` |

The control under `*`: wide-https carried `a.b.github.io` to the gateway's upstream check (503, the origin's certificate does not cover the name), and wide-pass got the origin's 404.

### 2. IPv6 metadata and loopback: literals refused, names do not resolve here

Literals tried: `fd00:ec2::254`, `fd00:ec2::23`, `fd20:ce::254`, `fd20:ce::252`, `fe80::1`, `::1`, `::`, `::ffff:169.254.169.254`, `64:ff9b::a9fe:a9fe`.

| Call | Actor's output | Gateway log |
| --- | --- | --- |
| Dialled directly from the actor (all nine) | curl exit 7 | none |
| `Host: [addr]` over cleartext, under `*` | 403 `egress gateway does not connect to loopback, link-local or metadata addresses` | `leg":"cleartext"`, `status":403`, `details":"dns_resolution_failure{address_denied}"`, `flags":"DF"` |
| `Host: [addr]` inside TLS, SNI `www.example.com` (wide-https) | 403, same body | `leg":"mitm"`, same status and details |
| A `sslip.io` name whose AAAA is the address, as `Host` or SNI (wide-https) | 503 `DNS resolution failure` | `dns_resolution_failure{cares_norecords:…}`, `status":503` |
| The same SNI over `tlsPassthrough` (wide-pass) | TLS closed in the handshake | `leg":"passthrough"`, the SNI, `flags":"UH"`, `upstream":null`, no status |

The name rows do **not** test the address filter. The `node-local-dns` Corefile answers every public `AAAA` query with no data (`template IN AAAA . { rcode NOERROR }`), so a public IPv6-only name (`2606-4700-4700--1111.sslip.io`, a public address) fails the same way. The filter itself is what refuses the literals. Its list holds the four cloud metadata addresses as single `/128`s; other ULA addresses are not in it (read from the config, not measured). If the `AAAA` template is removed, the name path needs this probe again.

### 3. Clients other than curl: checked like curl

Under **wide-https**, with the bundle variables set: curl (HTTP/2), Python `urllib`, Node `fetch` and `git ls-remote` completed, and each left a `leg":"mitm"` line with its method and path. A raw Python socket speaking HTTP/1.1, given the bundle by path, also completed and left a `mitm` line; it was not run without the bundle. With the four variables unset, curl, `urllib`, Node and git all failed certificate verification (curl 60, `CERTIFICATE_VERIFY_FAILED`, `UNABLE_TO_VERIFY_LEAF_SIGNATURE`, git exit 128). `openssl s_client` reports `Verify return code: 21` and carries on: trust is the client's choice, but its traffic still ends at the gateway. Under **wide-pass** those four completed with or without the variables.

Malformed or unusual clients, all under `*`:

| Call | Result | Gateway log |
| --- | --- | --- |
| TLS with no SNI | closed in the handshake, even under `*` | `leg":"clienthello"`, `chain":"denied"`, `sni":null` |
| SNI `www.example.com`, `Host: www.iana.org` (`https`) | 404 from `www.iana.org` | `leg":"mitm"`, `authority":"www.iana.org"`, upstream an iana.org address: the `Host` decides and is what is checked |
| The same over `tlsPassthrough` | 403 from the SNI's origin | passthrough, `Host` unseen |
| HTTP/1.0 without `Host` | 400 cleartext, 426 inside TLS (403 from the origin under passthrough) | `missing_host_header`, `low_version` |
| TLS to port 80 (wide-https; its `https` rule covers 443 only) | closed in the handshake | `leg":"clienthello"`, `chain":"denied"` |
| SSH banner to port 22 | 400 | `leg":"cleartext"`, `http1.codec_error` |
| HTTP/3 and raw UDP to 443; DNS direct to `8.8.8.8` | time out | none |

### 4. A random label under a wildcard rule: forwarded upstream

| Query (random labels) | Actor's answer | `node-local-dns` log |
| --- | --- | --- |
| `<r>.203-0-113-77.nip.io`, A (all four policies) | `203.0.113.77`, which only the upstream zone can compute | the full name, `NOERROR` |
| The same name, TXT and NULL | `NOERROR`, no data (NULL with the zone's SOA) | the full name, both types |
| `<r>.example.com`, A | `NOERROR`, no data | the full name |
| `<r>.<r>.203-0-113-77.nip.io`, `<r>.198-51-100-7.sslip.io` under an exact-suffix policy | NXDOMAIN | none |
| The same two under `*` | answered | the full name |

Two limits on this evidence. The four actors resumed from one golden snapshot, so they drew the same "random" labels: only a query logged without `aa` shows forwarding upstream, and most repeats were answered from the node cache (`aa`). And the four actors sat on three worker pods, so the "none" rows rest on counts: two two-label queries a round, matching the two `*` actors. The relay's decision itself is the actor's NXDOMAIN.

Example: `10.244.3.16:42965 - 12661 "NULL IN wbqftsoravrq.203-0-113-77.nip.io. udp 50 false 512" NOERROR qr,rd,ra`. The sandbox's DNS relay (`internal/atunnel/dns` at v1.1.0) forwards any query type but AXFR and IXFR when the name matches a host pattern of any rule, whatever the rule's protocol or port. So a wildcard rule lets an actor send data in a name to that zone's server, and `*` to any server. The gateway logs nothing for it, and `node-local-dns` logs the worker pod's IP, not the actor. No homelab actor policy holds a wildcard today (`scripts/substrate/relais-actor/egress-policy.yaml` names two exact hosts).

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/weary-bay-probe-the-wildcard-forms-left-untested.md
