+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# print_document panics on a closed stdout pipe

## Question

(2026-11-27): `print_document` panics when stdout is a closed pipe (`relais status --json | head -0`), and `status`, `run` and `report` keep their own `--json` error shapes outside an-t32's `{error, exit}` contract (for shared-state commands only). Should a closed pipe exit quietly, and should those three commands join the contract?

## Look at

- `print_document` in `crates/relais/src/cli/`.
- an-t32's `{error, exit}` contract.

## Answer looks like

A closed-pipe test that exits without a panic, and those commands' error shapes either on the contract or recorded as deliberate.
