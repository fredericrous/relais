+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# tick path and stranded spawn eprintln calls panic on a closed stderr

## Question

Filed from the leftovers of [sour-snail](sour-snail-stranded-and-reclaim-notes-survive-a-closed-stde.md) (greenlift PR #1853, merged as 9bb142b2c8). Its stranded and reclaim notes now keep their exit status when stderr is closed, but `programme tick` can still panic with exit 101 on a closed stderr through `eprintln!` lines outside that ticket: the greenlift crate's tick path and `stranded/spawn.rs`. Each should print through the crate's closed-stderr-safe say helper, with `clippy::print_stderr` denied where it applies, and a closed-stderr test should reach one converted line and see the usual exit code.

## Look at

- The `eprintln!` calls on the tick path in the greenlift crate, and `crates/greenlift/src/cli/programme/stranded/spawn.rs`.
- The say helper that sour-snail used for its notes (`ctx::say` and `programme::say`).
- The open [bright-fiord](bright-fiord-programme-crate-eprintln-calls-left-panic-on-a-c.md), which covers the programme crate's `disk_floor.rs`, `sweep_spawn.rs` and `reap/give_back.rs`, and the open [lush-monk](lush-monk-launch-lines-before-a-claim-release-survive-a-cl.md), which also names `disk_floor.rs`. Skip any line those two already cover; whichever lands first answers that line for both.

## Answer looks like

Each `eprintln!` on the tick path and in `stranded/spawn.rs` prints through the say helper, so `programme tick 2>&1 | head` exits with its usual status and prints no panic, with a test that closes stderr on one converted path. Lines that bright-fiord or lush-monk already own are listed as left to them.

## Resolution

gist: `programme tick` with a closed stderr runs every step and exits as it does with stderr open

Every `eprintln!` and `eprint!` that the `greenlift` crate can reach from `tick`
(`drive`, `watch`, `notify`, `check`'s fetches, the budget step of
`orchestrator.rs` and `append_trip`) now drops a failed write, with
`clippy::print_stderr` denied on those modules. Closed-stderr tests in
`crates/greenlift/tests/programme_drive.rs` fail with 101 on the old sources.

Left to [bright-fiord](bright-fiord-programme-crate-eprintln-calls-left-panic-on-a-c.md),
which landed first: every `greenlift-programme` line, `stranded/spawn.rs`,
`disk_floor.rs`, `sweep_spawn.rs` and `reap/give_back.rs` included.
[lush-monk](lush-monk-launch-lines-before-a-claim-release-survive-a-cl.md)
owns the claim-holding commands.

Not changed: a once-only line lost to a closed stderr still counts as said.

Plan: [tick survives a closed stderr](../../plans/2027-01-01-tick-survives-closed-stderr.md).
