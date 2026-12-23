+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# relais's actor denial source counts non-HTTP refusals

## Question

Filed 2026-12-23 by the fold of t64 (PR #1281). t64 measured that a non-HTTP
attempt over TCP through `atenet-egress` leaves a JSON line in one of two forms
that `relais::actor_denials` does not count, since it wants `chain":"denied"`
or a 403, so it reports these refusals as nothing:

- a `leg":"clienthello"` line with `chain":null` and `flags":"NR"`, carrying
  the `destination` IP and port;
- a `status":400` line with `details":"http1.codec_error"` and
  `authority":null`; its target is only on the `[egress]` line beside it.

Count both as denials for the actor's SAN, the second taking its target from
the adjacent `[egress]` line. Also count a `bad address` failure as a failed
lookup, as the NXDOMAIN case is. Work it with or after t65, which reshapes the
same module (typed reasons, skipped-line counts); do not duplicate that work.

## Look at

- t64's Resolution, "Probe 2: a non-HTTP port", for the exact lines.
- `actor_denials.rs` on main and its tests; t65's ticket.

## Answer looks like

Both line forms and `bad address` are counted, each with a test built from
t64's measured lines; `cargo test -p relais --lib actor_denials` passes.
