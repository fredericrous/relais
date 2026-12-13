+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# `a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock` fails under heavy load

## Question

Filed from f84's final answer (#959). `programme_cli::a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock` fails in the full `cargo test` run while the host is heavily loaded and passes when run alone; f84 does not touch `programme list` or signal handling. Is the test's timing (when the signal is sent, how long it waits for the child to exit) too tight for a loaded host, or does the fetch path leave a fetch or lock behind when the signal lands late? Compare f92 and f97, which hit the same class of failure.

## Look at

- `crates/relais/tests/programme_cli.rs`: the test and the wait it makes before and after the signal.
- `docs/programmes/follow-ups/f92-native-tests-fail-under-host-load.md`.

## Answer looks like

The test passes in a full run under load (a stress run of it, with the count named), by an event wait in place of a fixed delay; or a Resolution naming a real leak of a fetch or lock and its fix.
