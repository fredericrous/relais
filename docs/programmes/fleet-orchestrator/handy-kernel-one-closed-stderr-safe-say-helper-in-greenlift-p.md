+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# one closed-stderr-safe say helper in greenlift-programme

## Question

Filed from the leftovers of [arctic-cave](arctic-cave-reap-path-eprintln-calls-panic-on-a-closed-stder.md) (greenlift PR #1810; low). The reap path's stderr lines now drop a write error, but the programme crate does it three ways: inline `writeln!` in `reap.rs` (`remove_recorded`) and `worktree_budget.rs` (`record`), and a private helper in `claim/store.rs`. Should `greenlift-programme` have one shared closed-stderr-safe `say` helper that all three use?

## Look at

- `writeln!` to stderr in `programme/reap.rs` `remove_recorded` and `programme/worktree_budget.rs` `record`.
- The private stderr helper in `claim/store.rs`.
- `ctx::say` in the CLI, the pattern it mirrors.

## Answer looks like

One helper in `greenlift-programme` used by the three sites, `clippy::print_stderr` still denied there, and the closed-stderr signal tests in `crates/greenlift/tests/programme_drive.rs` still green.

## Resolution

gist: `greenlift-programme` has one `programme::say` (closed-stderr safe); `claim/store.rs`, `reap.rs`, `worktree_budget.rs` (two lines), `repos.rs`, `herdr/open.rs` and `herdr/sweep.rs` use it, `clippy::print_stderr` stays denied, and the closed-stderr tests in `programme_drive.rs` pass.
