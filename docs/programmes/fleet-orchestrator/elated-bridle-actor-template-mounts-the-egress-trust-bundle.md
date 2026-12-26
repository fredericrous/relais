+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["homelab"]
+++
# Actor template mounts the egress trust bundle

## Question

flat-oyster (closed 2026-12-23) measured that an actor does not trust the
gateway's CA by itself: a call to an `https` rule without `-k` fails with
`unable to get local issuer certificate` unless the actor's template mounts
the egress trust bundle and the client is pointed at it. The homelab's
`scripts/substrate/relais-actor/actor-template.yaml` mounts none, so an
`https` rule added to a relais actor's policy would fail its TLS calls.

Decide and land the template change: mount the trust bundle (as the probe's
template did, a `systemInfo` volume holding `egress-mitm.ate.dev` and
`system-roots.ate.dev`) and point the clients at it, as upstream
`docs/guides/egress-trust-bundle.md` at v1.1.0 describes.

## Look at

- flat-oyster's Resolution, section 4 (the CA measurement and its template).
- homelab `scripts/substrate/relais-actor/actor-template.yaml`.
- Upstream `docs/guides/egress-trust-bundle.md` at Substrate v1.1.0.

## Answer looks like

A homelab PR that mounts the trust bundle in the actor template and sets the
client trust path, with a live check: an actor carrying an `https` rule
completes an unauthenticated GET to a public host without `-k`. The Resolution
names the PR and the check's output.

## Resolution

gist: the three relais actor templates in homelab mount the egress trust bundle and point curl, git, node and python at it; an actor with an `https` rule gets `200` without `-k`.

Landed 2026-12-26 in [homelab PR 2563](https://git.daddyshome.fr/fredericrous/homelab/pulls/2563): `scripts/substrate/relais-actor/actor-template.yaml`, `harness-check.sh` and `scripts/substrate/ticket-launch/launch.sh` (the ticket actors, which the question did not name) carry the `systemInfo` volume (`egress-mitm.ate.dev`, `system-roots.ate.dev`), mounted at `/run/ate/egress-trust-bundle`, and `SSL_CERT_FILE`, `GIT_SSL_CAINFO`, `NODE_EXTRA_CA_CERTS` and `REQUESTS_CA_BUNDLE`.

Live check, two throwaway actors in a scratch atespace (templates from the YAML and from `launch.sh`), policy `https` `example.com:443`, the same output from both, unauthenticated, no `-k`:

```
MARK env: /run/ate/egress-trust-bundle/trust-bundle.pem 149 certs
MARK curl: rc=0 200
MARK curl-unset: rc=60  (certificate not verified)
MARK git: rc=128 fatal: repository 'https://example.com/x.git/' not found
MARK git-unset: rc=128 ... server verification failed: certificate signer not trusted
MARK node: rc=0 200
MARK node-unset: rc=1 UNABLE_TO_VERIFY_LEAF_SIGNATURE
MARK python: rc=0 200
MARK python-unset: rc=1 CERTIFICATE_VERIFY_FAILED
```

The actors, policies, templates and atespace are deleted.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/elated-bridle-actor-template-mounts-the-egress-trust-bundle.md
