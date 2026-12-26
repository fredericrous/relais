+++
type = "task"
mode = "afk"
status = "open"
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
