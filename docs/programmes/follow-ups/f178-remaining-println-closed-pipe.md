+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Text commands outside f146's nine still panic on a closed pipe

## Question

Filed from [f146](f146-text-commands-quiet-stdout.md)'s final answer (PR #1039). f146 moved nine commands onto `out_line!`/`out_text!`. Six more files still print with `println!`/`print!`: `crates/relais/src/cli/decide.rs`, `evidence.rs`, `feedback.rs`, `report.rs`, `trust.rs` and `programme/launch.rs`. When stdout is a closed pipe these panic with exit 101, and when the disk is full they panic instead of exiting 1. Do they all move onto the quiet writer in `crates/relais/src/cli/ctx.rs`? Does any of them need to stay on `println!`, for example one that calls `process::exit` before `settle_stdout`?

## Look at

- `out_line!`, `out_text!` and `settle_stdout` in `crates/relais/src/cli/ctx.rs`.
- f146's Resolution and `docs/plans/2026-12-14-text-commands-quiet-stdout.md`.
- `grep -c -E '\bprint(ln)?!' crates/relais/src/cli/{decide,evidence,feedback,report,trust}.rs crates/relais/src/cli/programme/launch.rs`.
- `moved_text_commands_into_a_closed_pipe_keep_their_exit` in `crates/relais/tests/shared_state_cli.rs`.

## Answer looks like

A merged change in which each moved command, writing into a closed pipe, keeps its exit code and does not panic, with a test for each. Or a Resolution that names each command left on `println!` and says why.
