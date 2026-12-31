---
status: done
branch: prog/fleet-orchestrator/handy-kernel-one-closed-stderr-safe-say-helper-in-greenlift-p
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/handy-kernel-one-closed-stderr-safe-say-helper-in-greenlift-p
---
# One closed-stderr-safe say helper in greenlift-programme

## Goal

`greenlift-programme` writes its stderr lines two ways: inline `writeln!`
in `reap.rs`, `worktree_budget.rs` (twice), `repos.rs`, `herdr/open.rs` and `herdr/sweep.rs`, and a private
`say` in `claim/store.rs`. Give it one shared helper, `programme::say`,
that drops the write error (a closed stderr panics `eprintln!`), and use
it at every site. Behaviour does not change.

## Change

1. New `crates/greenlift-programme/src/programme/say.rs`:
   `pub(crate) fn say(line: fmt::Arguments<'_>)` doing
   `let _ = writeln!(io::stderr(), "{line}")`. Registered in `mod.rs`.
2. `claim/store.rs` drops its private `say` and imports the shared one.
3. `reap.rs`, `worktree_budget.rs` and `repos.rs` call `say(format_args!(..))`
   in place of the inline `writeln!`; the `#[deny(clippy::print_stderr)]`
   attributes stay, and unused `Write` imports go.

## Verification

- Change 3 also covers `herdr/open.rs` and `herdr/sweep.rs` (found by the
  implementation review), so no inline `writeln!` to stderr is left.
- `cargo clippy -p greenlift-programme --all-targets`: expected no warning;
  observed 0 warnings after the import cleanup.
- `cargo test -p greenlift --test programme_drive -- closed a_held_list_lock_is_said_once`
  on the final tree (after the herdr conversion and import cleanup):
  expected the closed-stderr tests and the `repos.rs` line (said once)
  pass; observed `7 passed; 0 failed`. `cargo test -p greenlift-programme herdr`
  also passed, and clippy ran after the import cleanup.
- The tests reach `say` only through sites they already exercise; the
  message texts are unchanged, so no new test is added (review finding 3,
  low risk, behaviour identical to the inline code it replaces).
