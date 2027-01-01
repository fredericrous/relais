+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# programme crate eprintln calls left panic on a closed stderr

## Question

Filed from the leftovers of [handy-kernel](handy-kernel-one-closed-stderr-safe-say-helper-in-greenlift-p.md) (greenlift PR #1848, merged as f750787a8d); they predate that change. `greenlift-programme` now has one closed-stderr-safe `programme::say`, but its reviews named `eprintln!` calls in the crate that still panic when stderr is a closed pipe: `programme/disk_floor.rs:53`, `programme/sweep_spawn.rs:112` and `programme/reap/give_back.rs:184`. Should each print through `programme::say`, under a `clippy::print_stderr` deny?

## Look at

- The `eprintln!` calls in `crates/greenlift-programme/src/programme/` `disk_floor.rs`, `sweep_spawn.rs` and `reap/give_back.rs`, and any other `eprintln!` left in the crate.
- `programme::say` in `crates/greenlift-programme/src/programme/say.rs`.
- The open [lush-monk](lush-monk-launch-lines-before-a-claim-release-survive-a-cl.md), which also names `disk_floor.rs`; whichever lands first answers that line for both.

## Answer looks like

No `eprintln!` left in `greenlift-programme`'s `src`, `clippy::print_stderr` denied crate-wide, and a test that closes stderr on a path reaching one converted line and sees the usual exit code, not 101.

## Resolution

gist: no stderr line of `greenlift-programme` can panic on a closed stderr, and a crate-wide `clippy::print_stderr` deny keeps it so

Yes. All 13 `eprintln!` calls left in the crate (the three files named above,
and `main_ci.rs`, `outage.rs`, `stranded/spawn.rs`, `watch/resume.rs` and a
test of `reap.rs`) print through `programme::say`. `lib.rs` denies
`clippy::print_stderr`, and the four item-level denies are gone. A test in
`crates/greenlift/tests/programme_drive.rs` closes stderr on a `programme tick`
that warns from `sweep_spawn.rs` and `disk_floor.rs`: it exits as with stderr
open, and with 101 on the old sources.

[shy-walrus](shy-walrus-tick-path-and-stranded-spawn-eprintln-calls-pani.md)
keeps the `greenlift` crate's tick path; its `stranded/spawn.rs` line is done here.

Plan: [programme crate survives a closed stderr](../../plans/2027-01-01-programme-crate-survives-closed-stderr.md).
