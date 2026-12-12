+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Run the child-cycle check on the verify children in CI

## Question

t22 split `crates/greenlift-verify/src/verify/mod.rs` into child modules, but
`scripts/check-child-cycles.py crates/greenlift-verify/src/verify` is not in `Makefile`
or `.github/workflows/ci.yaml`. `make lint` runs the policy and doctor checks, and CI runs
only the ledger, runner, cli, coordinator and admission checks, so the policy and doctor
children are not checked in CI either. Should the verify, policy and doctor children be
checked the same way?

## Look at

- `Makefile`, the `lint:` target, the `check-child-cycles.py` lines (lines 36-42).
- `.github/workflows/ci.yaml`, the `check-child-cycles.py` steps (lines 79-83).
- `docs/programmes/relais-modularise/t22-split-verify-mod.md`, Resolution.

## Answer looks like

`make lint` and the CI job run `check-child-cycles.py` on `crates/greenlift-verify/src/verify`,
`crates/greenlift-policy/src` and `crates/relais/src/doctor`, and each prints `CYCLES: none` on main.
If the check finds a cycle, the split is fixed, not the check.
The `greengate.conf` line is not in this ticket: it needs the person's `greengate trust`
(see t28 for the same step on admission).

## Resolution

gist: `make lint` and CI run the child-cycle check on the verify, policy and doctor children.

Yes. `make lint` already ran policy and doctor; it gained the verify line. CI gained
all three. The verify check exited 2 on main (`use super::*;` in `terminal_tests.rs`,
a glob the check refuses, not a cycle); the split was fixed by naming
`run_observed`, the check left alone. Each of the three prints `CYCLES: none`.
The `greengate.conf` line stays the person's `greengate trust` step (as t28).
