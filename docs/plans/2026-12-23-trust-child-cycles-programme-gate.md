---
status: active
branch: prog/relais-modularise/t39-trust-child-cycles-programme-gate
repos: [relais]
adrs: []
ticket: relais:relais-modularise/t39-trust-child-cycles-programme-gate
---
# Trust the child-cycles-programme gate line

## Review panel
👉 **Decide:** none — approved by the programme's approval (ticket session).
One config line, no code; no further panel.

## Goal
Add `child-cycles-programme` after `child-cycles-doctor` in `greengate.conf`, run
`greengate trust`, merge through a PR, so a cycle among the programme children is
refused at pre-commit. The checker reports `CYCLES: none` on that tree today.

## Steps
1. Add the line (exact text from the ticket).
2. `greengate trust` in the worktree.
3. Close the ticket with a Resolution.

## Verification

- `python3 scripts/check-child-cycles.py crates/greenlift-programme/src/programme` exits 0, prints `CYCLES: none`.
- `greengate trust` accepted the config (trusted 02e034a4c); `greengate list` declares `child-cycles-programme` and `greengate trust --show` reports the config "trusted here". The gate only runs on staged `.rs` files under its scope, so no commit here exercised it.
