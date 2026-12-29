---
status: done
branch: prog/follow-ups/topaz-skiff-repair-red-main-lint-since-ceecc5115
repos: [relais]
adrs: []
ticket: relais:follow-ups/topaz-skiff-repair-red-main-lint-since-ceecc5115
---
# Repair red main lint

## Goal
`lint (fmt, clippy -D warnings)` passes on main again.

## Cause
The step `clippy on the Windows target` (`make lint-windows`) failed:
`set_origin_reads_wall` (`gitgate.rs:493`, test-only) is called only from
`#[cfg(unix)]` tests, so on the Windows target it is dead code. Introduced by
PR #1618 (ceecc5115).

## Outcome
Reproduced with `make lint-windows` on dadebc5408 (exit 2, that error);
gating the setter `#[cfg(all(test, unix))]` fixed it (exit 0, `cargo fmt
--check` and `cargo clippy --all-targets -- -D warnings` exit 0). PR #1636
merged the same change first, so this branch carries no code: only the
ticket closure. CI run 52567323678 on a9fa67d66: lint job conclusion `success`.
