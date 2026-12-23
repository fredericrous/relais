+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t33-crate-programme"]
repos = ["relais"]
+++
# Break the four child cycles of greenlift-programme and gate them

## Question

`python3 scripts/check-child-cycles.py crates/greenlift-programme/src/programme` reports four cycles (t33, 2026-12-16): `budget -> orchestrator -> budget`, `host -> watch -> host`, `session_state -> host -> watch -> session_state` and `watch::resume -> watch::roots -> watch::resume`. It also refuses `use super::*;` in the test module of `owner_record.rs`, whose attribute is `#[cfg(all(test, unix))]`, which the script does not read as a trailing test module. Break the cycles, then wire `child-cycles-programme` into the Makefile, CI and `greengate.conf` (the person runs `greengate trust`).

## Look at

- `scripts/check-child-cycles.py`, `greengate.conf` lines 69-76, the Makefile `lint:` target and `.github/workflows/ci.yaml`.
- t29 and t32 for the wiring shape.

## Answer looks like

The script prints `CYCLES: none` for the crate, and the three gate files name it.

## Resolution

gist: the four child cycles of `greenlift-programme` are broken (#1139); `child-cycles-programme` runs in the Makefile and CI, and its `greengate.conf` line is added and trusted by [t39](t39-trust-child-cycles-programme-gate.md) (PR #1317). The checker reports `CYCLES: none`.

decided-by: agent (ADR-0080), closed by the fold of t39, 2026-12-23; reopen: set status = "open" in docs/programmes/relais-modularise/t37-programme-children-cycles.md
