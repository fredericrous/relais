---
status: done
plan-id: t29-verify-child-cycles-wiring
branch: prog/relais-modularise/t29-verify-child-cycles-wiring
repos: [relais]
ticket: relais:relais-modularise/t29-verify-child-cycles-wiring
---
# Run the child-cycle check on the verify children

## Goal

`make lint` and CI run `check-child-cycles.py` on the verify, policy and
doctor children. `make lint` already has policy and doctor; it lacks verify.
CI lacks all three.

## Approach

- `Makefile`: add the verify line.
- `.github/workflows/ci.yaml`: add the verify, policy and doctor steps and
  update the comment that counts the split directories.
- On main the verify check exits 2: `terminal_tests.rs` has `use super::*;`,
  which the check refuses. The split is fixed, not the check: name the one
  import (`run_observed`).
- Not in this ticket: the `greengate.conf` line (needs the person's `greengate trust`).

## Verification

- The three commands each print `CYCLES: none` and exit 0.
- `cargo test -p greenlift-verify --no-run` compiles.

## Code review

relais: none — a CI wiring line and one import in a test module.

## Implementation review

- implementation-review: approve; no findings. Drift: two `unmapped` (CI wiring owned by no feature), advisory.
