+++
type = "task"
mode = "afk"
status = "open"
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
