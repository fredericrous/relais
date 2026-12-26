---
title: Repair red main, Windows build of migrate tests
status: approved
ticket: relais:follow-ups/dandy-coyote-repair-red-main-lint-and-test-windows-latest-sin
---

# Repair red main: lint and test (windows-latest)

## Goal

Make `lint (fmt, clippy -D warnings)` (its Windows-target clippy step) and
`test (windows-latest)` pass on main.

## Cause

`crates/greenlift/src/migrate/tests.rs` calls
`greenlift_core::test_support::prime_script`, which is `#[cfg(unix)]`, outside
its own `#[cfg(unix)]` block. Both jobs fail to compile the lib test on the
Windows target with E0425 (run 51909783249). It arrived with the move of
repository and formula into greenlift (#1494 and its predecessor).

## Change

Move the `prime_script` call inside the existing `#[cfg(unix)]` block.

## Verification

`cargo test -p greenlift migrate`, `cargo fmt --check`, and a Windows-target
`make lint-windows` where the toolchain allows; then CI `conclusion` on the PR.
