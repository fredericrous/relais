+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# programme_watch tests fail locally, pass on CI

## Question

In lemon-cave's session (2026-12-25), 3 `programme_watch` tests failed
locally twice, a partly different set each time, and passed on CI. The
cause is not established. polite-pebble (closed) fixed a collision under
nextest; this is a local `cargo test` run.

## Look at

- `crates/relais/tests/programme_watch.rs`: shared paths, environment
  variables, timers or state directories between tests.
- polite-pebble's Resolution.

## Answer looks like

- The cause, shown by a run that fails every time under a forced load, or
  a written account of what was tried.
- A fix that removes the race; a longer timeout or a retry alone is not
  enough, and the tests must not get slower.
