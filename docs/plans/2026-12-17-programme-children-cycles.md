---
status: done
branch: prog/relais-modularise/t37-programme-children-cycles
repos: [relais]
ticket: relais:relais-modularise/t37-programme-children-cycles
plan-id: p-01MA15VGJB34XMWZCQB3R7BD23
---
# Break the child cycles of greenlift-programme and gate them

## Review panel

none — approve if the moves are behaviour-neutral. Panel: backend, lang:rust (sonnet); other seats not run, no new contract.

## Full reviews (reference)

backend approve-with-changes; lang:rust approve-with-changes (`pub(super) use` rejected: `herdr` is outside `watch`).

## Goal

`python3 scripts/check-child-cycles.py crates/greenlift-programme/src/programme`
prints `CYCLES: none`, and the Makefile `lint:` target, CI and `greengate.conf`
run it. No behaviour changes.

## Phases

### Phase 1 — break the cycles

Touches `crates/greenlift-programme/src/programme/owner_record.rs`, `crates/greenlift-programme/src/programme/drive.rs`, `crates/greenlift-programme/src/programme/leftovers.rs`, `crates/greenlift-programme/src/programme/watch/roots.rs`, `crates/greenlift-programme/src/programme/watch/resume.rs`, plus `orchestrator.rs`, `host.rs`, `launch.rs` and `mod.rs` in the same directory (doc-link and import edits, the new `leftovers` module).

### Phase 2 — wire the gate

Touches `Makefile`, `.github/workflows/ci.yaml`, `greengate.conf`.

## Steps

1. `owner_record.rs`'s test module (`#[cfg(all(test, unix))]`, which the script does not read as a test module) names what it uses instead of `use super::*;`. The script is left alone: widening its marker also catches the test-only item at `verify/mod.rs:36`.
2. Doc links that only close a cycle become code spans: `orchestrator` ->
   `budget` and `host` -> `watch::judge`.
3. `LEFTOVERS_RULE` moves from `drive` to a new `leftovers` module, so
   `launch` and `watch::roots` no longer reach into `drive` (breaks
   `drive <-> launch`).
4. `utc_stamp` moves from `watch::resume` to `watch::roots` (re-exported from
   `resume`, so `herdr` is unchanged), breaking `resume <-> roots`.
5. Wire `child-cycles-programme` into the Makefile and CI. The `greengate.conf`
   line waits for the person's `greengate trust` (a commit touching it is
   refused while its trust is stale); the ticket Resolution carries the line.

## Verification

Base tree: the script lists the cycles and exits non-zero. Head tree: it prints
`CYCLES: none`; the other `check-child-cycles.py` targets of `make lint` still
do; `cargo test -p greenlift-programme` and `cargo clippy -p greenlift-programme
--all-targets -- -D warnings` pass.

Observed on the tree rebased onto origin/main (2026-12-19):

- `origin/main`, the script on `crates/greenlift-programme/src/programme`: exit 2, reporting the glob import ``owner_record.rs: `use super::*;` ``.
- Head: exit 0, prints `CYCLES: none`.
- `cargo clippy -p greenlift-programme --all-targets -- -D warnings`: exit 0.
- `cargo test -p greenlift-programme`: 512 passed, 0 failed.
- The other `check-child-cycles.py` targets of `make lint` were not rerun here.

## Deferred

The `greengate.conf` line of the Goal and Phase 2 is not in this branch: it waits for the person's `greengate trust` and rides the ticket Resolution (Step 5).

## Code review

- relais: none — the diff is module moves, doc-link edits and `pub use` re-exports only; the crate's tests check it

<!-- panel: repos=relais -->
