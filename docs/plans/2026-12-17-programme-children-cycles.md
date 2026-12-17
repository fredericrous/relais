---
status: open
branch: prog/relais-modularise/t37-programme-children-cycles
repos: [relais]
ticket: relais:relais-modularise/t37-programme-children-cycles
---
# Break the child cycles of greenlift-programme and gate them

## Goal

`python3 scripts/check-child-cycles.py crates/greenlift-programme/src/programme`
prints `CYCLES: none`, and the Makefile `lint:` target, CI and `greengate.conf`
run it. No behaviour changes.

## Steps

1. The script reads `#[cfg(all(test, unix))]` as a trailing test module, like
   `#[cfg(test)]` (`owner_record.rs` uses it), so its test `use super::*;` is
   not a production glob.
2. Doc links that only close a cycle become code spans: `orchestrator` ->
   `budget` and `host` -> `watch::judge`.
3. `LEFTOVERS_RULE` moves from `drive` to a new `leftovers` module, so
   `launch` and `watch::roots` no longer reach into `drive` (breaks
   `drive <-> launch`).
4. `utc_stamp` moves from `watch::resume` to `watch::roots` (re-exported from
   `resume`, so `herdr` is unchanged), breaking `resume <-> roots`.
5. Wire `child-cycles-programme` into the Makefile, CI and `greengate.conf`
   (the person runs `greengate trust`).

## Verification

The script prints `CYCLES: none`; `cargo test -p greenlift-programme` and
`make lint` pass.

## Code review

- relais: none — module moves with no behaviour change
