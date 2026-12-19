---
status: approved
branch: prog/homelab-offload/t62-actor-denial-source-parser
repos: [relais]
ticket: relais:homelab-offload/t62-actor-denial-source-parser
---
# relais reads an actor's denials from the gateway log

## Goal

Give the coverage model an actor source (t51's coverage rule): parse the
`atenet-egress` log for one actor's SAN and return verified denials, a
suspected NXDOMAIN count, and a coverage that is never Complete and Unknown
on the conditions t51 lists.

## Steps

1. New module `crates/relais/src/actor_denials.rs`, a pure function
   `read(&Query, Result<&str, &str>) -> ActorDenials`; no I/O, so the
   coordinator's later `kubectl logs` read feeds it text.
2. Verified: JSON `chain":"denied"`; JSON `status":403` with a null or absent
   `upstream` and `details` not `via_upstream`; and t46's `[egress]
   code=403 peer_san=<san>` form (exact SAN). A 403 with an upstream or
   `via_upstream` is not counted.
3. Suspected: count of `Could not resolve host`/`NXDOMAIN` lines in the
   actor's own output. Coverage is `Incomplete` at best.
4. Unknown: read failed; pod/log origin later than the run's start; no line
   for the SAN while the actor's output shows an allowed call.
5. Tests: the three lines quoted in t51, `via_upstream` not counted, read
   failure, late log start, window and SAN filtering, `[egress]` form.

## Verification

`cargo test -p relais --lib actor_denials`; the repository's checks via
`amont run`.
