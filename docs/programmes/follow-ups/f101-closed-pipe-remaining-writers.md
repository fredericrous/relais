+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Remaining stdout writers still panic or bypass `write_document` on a closed pipe

## Question

Filed from f58's Resolution (PR #812). `cli::ctx::write_document` now ends every `--json` document quietly on a closed stdout pipe. Two groups remain. Still panicking on `EPIPE`: text-mode `println!` (`relais status | head -0`) and the `native` plugin commands' JSON lines. Not on the shared writer, each already quiet on a closed pipe and writing raw text with no added newline: `counter::emit`, `programme::print_stdout`, `learn export-tasks`, `print_hook_answer` and the notifier. Should the panicking writers go through a shared quiet writer, and should the quiet ones move onto it too?

## Look at

- `write_document` in `crates/relais/src/cli/ctx.rs`.
- `println!` use in `relais status` text mode and the `native` plugin commands.
- `counter::emit`, `programme::print_stdout`, `learn export-tasks`, `print_hook_answer`, the notifier.
- `docs/plans/2026-12-10-print-document-closed-pipe.md`.

## Answer looks like

A closed-pipe test per previously panicking command (exit 0, empty stderr), and either the quiet raw-text writers on one shared writer or a Resolution saying why they stay as they are.

## Resolution

gist: text `status` and the `native` commands end quietly on a closed pipe; the five raw-text writers stay as they are.

- Panicking writers: `status` (text) and every `native` stdout line now go through `quiet_stdout` (`out_line!` / `out_text!`, `crates/relais/src/cli/ctx.rs`). `BrokenPipe` is dropped and latched; another write error is one `relais: writing stdout:` stderr line, then latched. The exit code is never changed by a failed stdout write (as `decide --json`); plumbing an error through every call site is not done. Test: `text_and_native_output_into_a_closed_pipe_exits_quietly` (exit 0, empty stderr) and 2 unit tests. `explain` shares the macro but has no seeded-run test.
- Quiet raw-text writers (`counter::emit`, `programme::print_stdout`, `learn export-tasks`, `print_hook_answer`, the notifier) stay: they write exact bytes with no added newline (a hook answer, a stream a reader parses), which `write_document`/`out_line!` would change, and each is already quiet on a closed pipe with a test.
- A real stdout failure (ENOSPC) is said once on stderr and the command still exits 0: reviewers asked for a nonzero exit; filed as f109 (`f109-stdout-write-failure-exit.md`; f104 in the plan, renumbered at the rebase), since the exit mapping of every `native` command is a contract the plugin reads. `print_pending_intents` (shared by `status` and `resume`) is quiet now while `resume`'s own lines still panic: the follow-up for `resume` should move them together.
- Still `println!`: `resume`, `recipe`, `install`, `plan`, `replay`, `orchestrator`, `coordinator`, `learn`, `run`, `doctor` text modes; not in this ticket's two groups.
- Plan: `docs/plans/2026-12-12-closed-pipe-remaining-writers.md`.
