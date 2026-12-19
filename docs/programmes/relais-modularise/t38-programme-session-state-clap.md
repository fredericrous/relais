+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t33-crate-programme"]
repos = ["relais"]
+++
# Move the clap derive out of greenlift-programme

## Question

`programme::session_state` derives `clap::ValueEnum`, so `greenlift-programme` depends on `clap` (t33's recorded tie, as t17's for `greenlift-report`). Move the derive to a mirror enum in the CLI layer and drop `clap` from the crate.

## Look at

- `crates/greenlift-programme/src/programme/session_state.rs` line 68 and its users in `crates/relais/src/cli`.

## Answer looks like

`cargo tree -p greenlift-programme -e normal` lists no `clap`, and the CLI's possible-values lists are byte-identical.

## Resolution

gist: `session_state::State` lost its clap derive; a `SessionStateArg` mirror in `cli/mod.rs` carries it, and `greenlift-programme` no longer depends on `clap`.

`cargo tree -p greenlift-programme -i clap` finds no such package. `relais native session-state --help` and the `--state bogus` error (stdout, stderr, exit 2) are byte-identical to main's. A parity test in `cli/mod.rs` pins each possible-value name to `State::as_str()`. Plan: `docs/plans/2026-12-17-session-state-clap-mirror.md`.
