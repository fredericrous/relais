+++
type = "task"
mode = "afk"
status = "open"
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
