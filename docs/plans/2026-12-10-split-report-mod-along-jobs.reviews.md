# Full reviews: Split report mod along its jobs

## Round 1 (body f41a9616de0f)

- backend (sonnet-5-5, 30k, 38 s): approve-with-changes.
  1. medium, accepted: parity covered 3 of 8 dimensions; diff every dimension.
  2. medium, accepted: the live ledger changes between runs; run both binaries on one snapshot.
  3. low, accepted: the waiver grep must cover all four files.
  4. low, accepted: the Picture should show `CohortReport::render` in `cohort.rs`.
- lang:rust (sonnet-5-5, 46k, 78 s): approve-with-changes.
  1. medium, accepted: `a_task_unknown_in_a_dimension_lands_in_the_named_unknown_bucket` calls the private `cohort_key`; it moves with its own `temp_dir`.
  2. low, accepted: the render helper tests use `super::render_check_timings`; name them and use `use super::*`.
  3. low, accepted: new internal surface is `pub(super)`.
  4. low, accepted: cite greenspotter's `[size]` function signal.
- tui (sonnet-5-5, 21k, 21 s): approve-with-changes.
  1. medium, accepted (merged): all 8 dimensions.
  2. low, accepted (merged): compare stderr and exit status.
- unix (sonnet-5-5, 22k, 24 s): approve-with-changes.
  1. high, accepted (merged): `relais report` imports into the ledger and the default `--since` follows the clock; snapshot, `--no-import`, fixed `--since`.
  2. medium, accepted (merged): compare stderr and exit status.
  3. low, rejected: text-mode `print!` panics on EPIPE; pre-existing and out of scope, filed to the inbox.

## Round 2 (body 5aa9714a64d4)

- backend: approve. New low, carried into implementation: make the no-ledger run a 19th pair with an expected result.
- lang:rust: approve.
- tui: approve.
- unix: approve-with-changes. New low, carried into implementation: `RELAIS_STATE_DIR` also moves the registry; copy `registry/` beside the snapshot, and leave the coordinator-snapshot branch to the end-to-end tests.

codex: not run (programme drive).
