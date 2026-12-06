+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Move the holdout fetch counter out of greenlift-core

## Question

`greenlift_core::test_support::fetch_count` counts `git ls-remote` asks and holdout tree fetches; only relais's `holdout` module and `runner/tests/holdouts.rs` use it. The `greenlift-core` cut (t08) moved it verbatim, so the lowest crate now carries an upper-layer test aid. Move it into relais under `cfg(test)` and repoint its three call sites, keeping `scripts/check-module-cycles.py` green (it allows one top-level `#[cfg(test)]` item per file, so the module needs its own file or a place inside the existing trailing `mod tests`). Do it with or before the `admission` cut (t13), which takes `holdout` into its own crate.

## Look at

- `crates/greenlift-core/src/test_support.rs` (the `fetch_count` module).
- `crates/relais/src/holdout.rs` (the two `record` calls) and `crates/relais/src/runner/tests/holdouts.rs` (the three readers).
- `scripts/check-module-cycles.py`, `production_lines`, for the one-`cfg(test)` rule.

## Answer looks like

`fetch_count` is gone from core, `cargo test -p relais --lib holdout` passes, `python3 scripts/check-module-cycles.py` exits 0, and the ticket names where it went.

## Resolution

`fetch_count` now lives in `crates/relais/src/holdout.rs` as
`pub(crate) mod fetch_count` inside the trailing `pub(crate) mod tests`, and
is gone from `greenlift-core`. The runner's holdout tests read it as
`crate::holdout::tests::fetch_count`. `scripts/check-module-cycles.py` now
accepts a visibility prefix on the trailing test module (it required a bare
`mod`); it exits 0. `cargo test -p relais --lib holdout`: 110 passed.
