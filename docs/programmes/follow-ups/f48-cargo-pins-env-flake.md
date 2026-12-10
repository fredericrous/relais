+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# cargo_pins_the_host_slot_for_tests fails when run with its heavy siblings

## Question

Found while chasing the setup-slot flake (#645). `verify::heavy::tests::cargo_pins_the_host_slot_for_tests` failed in 2 of 2 local runs of the test binary filtered to `verify::heavy`, at `tests.rs:1090`: `GREENHARNESS_HOST_SLOT` read `Err(NotPresent)` where `Ok("held")` was expected. It passes in CI and in the `verify:: procs:: runner::` subset. Does a sibling test set or remove that environment variable in the process while this one reads it, and should the test read the child command's environment rather than the process's?

## Look at

- `crates/relais/src/verify/heavy/tests.rs` around line 1090: `cargo_pins_the_host_slot_for_tests`.
- Every `std::env::set_var` or `remove_var` of `GREENHARNESS_HOST_SLOT` in `crates/relais/src` (tests included).

## Answer looks like

A repro (the `verify::heavy` filter, run through `greengate slot run`) that goes red, then a fix with the test reading the spawned command's env (or serialised with its writers); or a Resolution that says why it cannot reproduce.

## Resolution

gist: not a race: nothing writes `GREENHARNESS_HOST_SLOT` in the process; the test binary run outside cargo misses `.cargo/config.toml`'s `[env]`, so the guard stays strict and its messages now say so.

2026-12-10. No code in `crates/` calls `set_var` or `remove_var` on the
variable (the one `remove_var` is `RELAIS_PERMISSION_MODE`); `run.rs`'s
`env_remove` and the lease's `env.insert` change a child `Command` only.
The test, now `crates/greenlift-verify/src/verify/heavy/tests.rs:1239`,
reads the process env that cargo's `[env]` sets, and cargo applies `[env]`
only to processes it starts. The #645 investigation ran the test binary
directly.

Reproduced on fd3fb1528:
- the binary run directly, filtered to `verify::heavy`, in
  `greengate slot run`: this test red (`Ok("held:8160-0")`), 72 green;
- the binary run directly, this test alone, both variables unset: red
  (`Err(NotPresent)`) in 0.21 s, with no sibling running;
- `cargo test -p greenlift-verify … -- verify::heavy` in a slot: 73 green.

Not built: reading the child's env, or serialising with writers. There
are no writers, and either would drop what the test guards: the direct run
above passed 72 tests with a real `held:` marker and the host queue on.
Nor does it skip outside cargo. Each assertion now names its variable, the
cause and the command to run instead (`cargo test -- verify::heavy`), and
the `.cargo/config.toml` comment says the test is red when run directly.
