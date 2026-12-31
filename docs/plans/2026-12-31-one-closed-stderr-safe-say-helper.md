---
status: approved
branch: prog/fleet-orchestrator/handy-kernel-one-closed-stderr-safe-say-helper-in-greenlift-p
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/handy-kernel-one-closed-stderr-safe-say-helper-in-greenlift-p
---
# One closed-stderr-safe say helper in greenlift-programme

## Goal

`greenlift-programme` writes its stderr lines three ways: inline `writeln!`
in `reap.rs`, `worktree_budget.rs` (twice) and `repos.rs`, and a private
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

`cargo clippy -p greenlift-programme`, then the closed-stderr tests in
`crates/greenlift/tests/programme_drive.rs` and the crate's unit tests.
