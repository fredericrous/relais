+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A real stdout write failure still exits 0 in status and native

## Question

Filed from f101's Resolution. `quiet_stdout` says a non-`BrokenPipe` stdout failure (ENOSPC, EIO) once on stderr and latches, but the command still exits 0, so the plugin reading `native router-state` or `gate-stamp` sees success with truncated output. Should a process-wide "stdout failed" flag turn an otherwise-0 exit into `OperationalFailure` at the dispatch? This includes `native decide-nonce`, which mints a nonce and then prints it: on a failed write the nonce exists but nobody received it. Also move `resume`'s own `println!` lines onto `out_line!` with `print_pending_intents`, and decide whether the other text commands still on `println!` (`recipe`, `install`, `plan`, `replay`, `orchestrator`, `coordinator`, `learn`, `run`, `doctor`) move onto it too: they still panic on a closed pipe.

## Look at

- `quiet_write` and `STDOUT_ENDED` in `crates/relais/src/cli/ctx.rs`.
- `dispatch` in `crates/relais/src/cli/mod.rs` and `CliOutcome` in `crates/relais/src/cli/outcome.rs`.
- `docs/plans/2026-12-12-closed-pipe-remaining-writers.md`.

## Answer looks like

A test with a failing stdout writer (exit nonzero, one stderr line), or a Resolution saying why exit 0 stays.
