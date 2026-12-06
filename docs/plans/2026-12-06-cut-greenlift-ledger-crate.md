---
status: approved
branch: prog/relais-modularise/t14-crate-ledger
repos: [relais]
adrs: [ADR-0075, ADR-0076, ADR-0040, ADR-0089, ADR-0080]
ticket: relais:relais-modularise/t14-crate-ledger
---
# Cut the greenlift-ledger crate

## Picture
```
 relais (binary: routing, verify, runner, report, coordinator, ...)
        |
        v
 greenlift-ledger          the ledger (SQLite), plus RoutedBy
   |        |        \
   v        v         v
 core   policy   admission      nothing flows back up
```

## Goal
`relais-modularise` t14 (t02 row 4): move `ledger` out of `crates/relais`
into a new workspace member `crates/greenlift-ledger`, depending on
`greenlift-core`, `greenlift-policy` and `greenlift-admission`. The module's
`mod.rs` becomes the crate's `lib.rs`; relais reaches it as
`greenlift_ledger::<item>`.

## The two upward ties, cut
- `route::RoutedBy`: an enum of four stored names the ledger reads and writes.
  It moves into the ledger crate (`routed_by.rs`, re-exported at the root,
  its round-trip test with it). `route` and the other callers import it from
  `greenlift_ledger`; there is no re-export left in `route`.
- `verify::Receipt`: the ledger only reads `policy_hash` from a stored
  receipt. It now deserialises a one-field struct, so a receipt that is valid
  JSON with a policy hash but would not parse as a full `Receipt` no longer
  reads as corrupt. Recorded as the one behaviour difference.

## Non-goals
- No behaviour change beyond the above, no file split, no rename.
- No later cut, no shim.
- No test deleted or converted.

## Code review
- relais: backend, lang:rust, architect

## Changes
1. `git mv` the module; repoint callers (`crate::ledger` / `relais::ledger`
   to `greenlift_ledger`).
2. Widen to `pub` what relais reaches (`router`, `RankZeroOutcome`); gate the
   test-only helpers and `failpoint` on `cfg(any(test, feature = "testing"))`,
   with `testing` enabled from relais's dev-dependencies only.
3. The arm-boundary test reads the CLI tree in relais, the contract tree in
   core and the ledger tree here, where each lives.
4. Gates: `MEMBERS` gains the crate, flat-module crates are not keyed by
   module name (their `admission` and `router` would merge with relais's),
   `check-child-cycles` points at the new directory (Makefile, greengate.conf,
   ci.yaml).

## Verification
`cargo build -p greenlift-ledger`; `cargo check --workspace --all-targets`;
`cargo fmt --check`; clippy `-D warnings`; `cargo test --workspace`; the two
cycle scripts; `cargo tree -p greenlift-ledger`; the rebuild re-measure on a
quiet host if one comes.
