+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: all nine text commands moved onto `out_line!`/`out_text!`; none stays on `println!`.

Every non-test `println!`/`print!` in `recipe`, `install`, `plan`, `replay`, `orchestrator`, `coordinator`, `learn`, `run` and `doctor` now goes through the quiet writer in `crates/relais/src/cli/ctx.rs`. `run --protocol` needed no exception: its channel is `Wire::process()` in `greenlift-core`, and `run.rs`'s own stdout lines are only the accepted-run summary. None of the nine calls `process::exit`, so each reaches `settle_stdout`. Tests in `crates/relais/tests/shared_state_cli.rs`: `moved_text_commands_into_a_closed_pipe_keep_their_exit` (`doctor`, `recipe list`, `install --claude`, `learn last`, `orchestrator start`, exit 0, no panic) and `recipe list`/`learn last` added to the Linux `/dev/full` test. Plan: `docs/plans/2026-12-14-text-commands-quiet-stdout.md`.
