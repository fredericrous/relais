+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The remaining text commands still panic on a closed pipe

## Question

Filed from f125's Resolution. `recipe`, `install`, `plan`, `replay`, `orchestrator`, `coordinator`, `learn`, `run` and `doctor` still print with `println!`: a closed stdout pipe panics (exit 101), and a full disk panics too instead of exiting 1. Which of them move onto `out_line!` (`crates/relais/src/cli/ctx.rs`), and which stay (`run` under `--protocol`, where stdout belongs to the channel)?

## Look at

- `out_line!` and `settle_stdout` in `crates/relais/src/cli/ctx.rs`.
- `docs/plans/2026-12-13-stdout-write-failure-exit.md`.
- `grep -c 'println!' crates/relais/src/cli/{recipe,install,plan,replay,orchestrator,coordinator,learn,run,doctor}.rs`.

## Answer looks like

A test per moved command with a closed pipe (exit unchanged, no panic), or a Resolution naming each command that stays on `println!` and why.
