+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The machine.toml settings code has no feature file

## Question

Filed from the final answer of fleet-orchestrator t58 (2026-12-25, PR #1416). No
file in `features/` names the code that reads machine.toml's settings, so a change
there points at no feature and no scenario.

## Look at

- `crates/greenlift-policy/src/policy/machine.rs` and `policy/mod.rs`.
- `features/set-up-relais.md` and `features/work-programme-tickets.md`: extend
  one, or add a file.

## Answer looks like

- A feature file lists both source files and says what a person sees when a
  setting is valid, unknown or malformed, `[drive.cluster.<repo>]` included.

