+++
type = "task"
mode = "hitl"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Gate the verify, policy and doctor children with `child-cycles-*` in `greengate.conf`

## Question

t29 wired `scripts/check-child-cycles.py` for `crates/greenlift-verify/src/verify`,
`crates/greenlift-policy/src` and `crates/relais/src/doctor` into `make lint` and CI, and each
prints `CYCLES: none`. The pre-commit gate in `greengate.conf` has no line for them, so an edit that
creates a cycle in those children is not refused at commit. Should the three be gated the same way as
ledger, runner, cli and coordinator (and admission, t28)?

## Look at

- `greengate.conf`, the `child-cycles-*` lines (around lines 69-72).
- `Makefile`, the `lint:` target (lines 36-43), and `.github/workflows/ci.yaml` (lines 79-86).
- `docs/programmes/relais-modularise/t29-verify-child-cycles-wiring.md`, Resolution.
- `docs/programmes/relais-modularise/t28-admission-child-cycles-gate.md`: the same step for admission.

## Answer looks like

`greengate.conf` gains three lines next to the others, in the same form:

- `pre-commit  child-cycles-verify  crates/greenlift-verify/src/verify/**/*.rs  block  python3 scripts/check-child-cycles.py crates/greenlift-verify/src/verify`
- `pre-commit  child-cycles-policy  crates/greenlift-policy/src/**/*.rs  block  python3 scripts/check-child-cycles.py crates/greenlift-policy/src`
- `pre-commit  child-cycles-doctor  crates/relais/src/doctor/**/*.rs  block  python3 scripts/check-child-cycles.py crates/relais/src/doctor`

The person runs `greengate trust` (pre-commit refuses the edit until then, as with t28), then
`greengate agents-md`, commits, and closes the ticket. If a check finds a cycle, the split is fixed, not the check.

## Resolution

gist: `child-cycles-verify`, `child-cycles-policy` and `child-cycles-doctor` are gated at pre-commit, in the same form as the other child-cycles lines; the person ran `greengate trust` and the lines merged in #993.

decided-by: person (trust, 2026-12-13), change merged in #993; reopen: set status = "open" in docs/programmes/relais-modularise/t32-gate-verify-policy-doctor-children.md

- The three lines are the ones named under "Answer looks like", placed after `child-cycles-admission` (t28).
- Each check still runs in `make lint` and CI, as before.
- AGENTS.md did not change, so none was staged.

