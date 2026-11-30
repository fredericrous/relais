+++
type = "task"
mode = "afk"
status = "open"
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
