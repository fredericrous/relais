+++
type = "task"
mode = "afk"
status = "open"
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
