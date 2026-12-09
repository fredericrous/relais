+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# relais replay builds one SharedState per run

## Question

Filed from the relais inbox (2026-11-24, session f138271b). `relais replay` builds three `SharedState` instances per run (`load_machine`, `ctx::shared_state()`, `load_price_table` in `cli/replay.rs:302-385`). Build one and pass it, as an-t22 did for `relais run`.

## Look at

- `crates/relais/src/cli/replay.rs` around lines 302-385.
- an-t22's change to `relais run`.

## Answer looks like

replay builds one `SharedState` and passes it down, and a test counts one construction per run.

## Resolution

gist: already done: replay builds one SharedState (#605), and a census test pins one build per command (#614); no change.

The inbox line (2026-11-24) predates the fix. an-t25 (#605, 2026-11-26)
made `relais dataset replay` build one `SharedState` up front
(`cli/replay.rs`, `let shared = shared_state();`) and hand it down: the
tuning bounds and `RunConfig.shared_state` read the same instance, and
`load_machine`/`load_price_table` no longer appear in `replay.rs`. #614
then added the census test
`cli::ctx::...::one_state_per_command_tests::every_command_builds_its_shared_state_once`,
which counts builder calls per function in every `src/cli` file
(`replay.rs` included) and fails when a command builds more than one.
Re-run on origin/main 3467b5a5e (2026-12-09): `cargo test -p relais --bins
-- shared_state_once census`, 2 passed. No follow-ups.
