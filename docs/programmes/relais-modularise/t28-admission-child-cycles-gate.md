+++
type = "task"
mode = "hitl"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Gate the admission children with `child-cycles-admission` in `greengate.conf`

## Question

t21 split `crates/greenlift-admission/src/admission/mod.rs` into ten child modules. Its
child-cycle check runs in `make lint` and CI, but its `greengate.conf` gate line was not
added: pre-commit refused the edit (`greengate.conf changed since it was trusted`), and a
`greengate trust` is the person's step, which an afk ticket cannot take. t23 added its own
`child-cycles-coordinator` line the same way. Should the admission line be added, so the
check blocks at commit as the ledger, runner, cli and coordinator checks do? The policy and
doctor checks run in `make lint` but have no gate line either; that is left to their own tickets.

## Look at

- `greengate.conf`, the four `child-cycles-*` lines (around line 69).
- `docs/plans/2026-12-10-split-admission-mod.md`, the 2026-12-10 DEVIATION entry.
- `docs/programmes/relais-modularise/t21-split-admission-mod.md`, Resolution, "Checks".

## Answer looks like

`greengate.conf` gains `pre-commit  child-cycles-admission  crates/greenlift-admission/src/admission/**/*.rs  block  python3 scripts/check-child-cycles.py crates/greenlift-admission/src/admission`,
the person runs `greengate trust` on it, and a commit that adds a cycle among the admission
children is refused at pre-commit. AGENTS.md is regenerated with `greengate agents-md` in the
same change if it changes.

## Resolution

gist: `child-cycles-admission` is gated at pre-commit, as the ledger, runner, cli and coordinator checks are; the person ran `greengate trust` and the line merged in #993.

decided-by: person (trust, 2026-12-13), change merged in #993 (`chore(greengate): gate admission, verify, policy, doctor`); reopen: set status = "open" in docs/programmes/relais-modularise/t28-admission-child-cycles-gate.md

- The line is `pre-commit  child-cycles-admission  crates/greenlift-admission/src/admission/**/*.rs  block  python3 scripts/check-child-cycles.py crates/greenlift-admission/src/admission` in `greengate.conf`, after `child-cycles-coordinator`.
- A commit that adds a cycle among the admission children is refused at pre-commit. The policy and doctor lines went in with it under t32.
- AGENTS.md did not change, so none was staged.

