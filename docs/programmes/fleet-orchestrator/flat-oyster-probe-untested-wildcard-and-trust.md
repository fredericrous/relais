+++
type = "task"
mode = "afk"
status = "open"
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
