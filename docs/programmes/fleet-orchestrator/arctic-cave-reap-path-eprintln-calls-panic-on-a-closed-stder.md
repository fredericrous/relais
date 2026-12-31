+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# reap path eprintln calls panic on a closed stderr after a signal

## Question

Filed from the leftovers of [wiry-plaza](wiry-plaza-programme-reap-run-by-hand-defers-no-signal-and.md) (greenlift PR #1753). A hand-run `programme reap` now exits 130 or 143 on SIGINT or SIGTERM, but older `eprintln!` calls on the reap path, `say_notes` in `cli/programme/check.rs` among them, panic if Ctrl-C has also closed a piped stderr (`programme reap 2>&1 | head`). The reap then exits 101 instead of 130 or 143. Should the reap path's stderr writes go through a writer that drops a closed-pipe error, as the stdout writers do?

## Look at

- `eprintln!` calls reached from `programme reap` (`programme/reap.rs`, `cli/programme/check.rs` `say_notes`).
- The signal tests in `crates/greenlift/tests/programme_drive.rs` (`hand_run`).

## Answer looks like

A test signals a hand-run `programme reap` whose stderr is a pipe closed by the reader. The reap exits 130 or 143, not 101, and prints no panic.

## Resolution

gist: a hand-run `programme reap` with a closed stderr no longer exits 101; it keeps its own status (130, 143, 0, 1 or 2)

Yes. Every stderr line on the reap path now goes through a write that drops the
error: `ctx::say` in the CLI (`reap.rs`, `say_notes`, the top-level `Err` print
in `cli/mod.rs`) and `writeln!` in the two programme-crate lines
(`remove_recorded`, `worktree_budget::record`). `clippy::print_stderr` is denied
on each. Tests in `crates/greenlift/tests/programme_drive.rs` close the read end
of stderr and signal a hand-run reap (SIGINT 130, SIGTERM 143), and compare
unsignalled exits 0, 1 and 2 and stdout with an open stderr.

`say_notes` and the top-level print are shared, so other commands that use them
get the fix too.

Plan: `docs/plans/2026-12-31-reap-survives-closed-stderr.md`.
