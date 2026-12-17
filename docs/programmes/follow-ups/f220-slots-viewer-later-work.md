+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Slots viewer: the pieces Phase 1 left for later

## Question

`relais slots` (PR #1145, plan `docs/plans/2026-12-16-slots-viewer.md`) shipped
without three things. Which of them is worth doing now, and in what order?

1. `relais slots --json`, a machine-readable frame (a Non-goal of Phase 1).
2. A feature file for the slots viewer and the shared `cli/tui/` shell, so the
   drift check stops reporting 11 unmapped paths (`host_slots.rs`, `slots/*`,
   `tui/*`, `stdout.rs`, the 128+n signal outcomes in `outcome.rs`).
3. Dead-code warnings on the Windows target
   (`cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings`
   reports unused `to_root`, `rest`, `JoinHandle`, `Instant`): CI lints on Linux
   only, so nothing catches them.

## Look at

- `docs/plans/2026-12-16-slots-viewer.md` (Non-goals, Decision log, Outcome)
- `greenbelay drift` output on `crates/relais/src/cli/slots/`
- the clippy run above, for the exact unused items

## Answer looks like

Each of the three either done with a test or check, or dropped with a reason. The
Phase 2 `orchestrator` herdr space stays in the plan, not here.
