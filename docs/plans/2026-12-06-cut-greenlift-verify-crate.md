---
status: done
branch: prog/relais-modularise/t16-crate-verify
repos: [relais]
adrs: [ADR-0075, ADR-0076, ADR-0080]
ticket: relais:relais-modularise/t16-crate-verify
plan-id: p-01M968FP16MCRXKBK2D8VHSYEA
---
# Cut the greenlift-verify crate

## Review panel
👉 **Decide:** none: approve if cutting the crate with `baseline_key` generic over `Serialize` is acceptable.
📍 relais · 1 PR · next: commit, implementation review, land. Panel: backend, rust, architect, po, tui, unix (sonnet-5-5); codex: not run (programme drive).
**Changed by review:** a relais test pins `baseline_key` equal for a real `ToolVersions` and its JSON object; the `end.rs` doctest repointed; rebuild pass rule stated.
**Verdicts:** round 1: 6 approve-with-changes; round 2 backend approve-with-changes; 2 carried; words 288 → 409 (×1.42, review-driven checks only); remove 0, merge 0.

## Picture
```
 relais (binary: runner, report, coordinator, cli, ...)
        |
        v
 greenlift-verify      verify, repo, exhaustion
   |    |     |    |     \
   v    v     v    v      v
 core policy admission ledger routing     nothing flows back up
```

The picture shows the new crate sitting on the five below it, with the binary above.

## Goal
`relais-modularise` t16 (t02 row 6): move `verify`, `repo` and `exhaustion`
out of `crates/relais` into a new workspace member `crates/greenlift-verify`,
on top of crates 1-5. relais reaches it as `greenlift_verify::<module>::<item>`.

## Upward ties, cut
- `verify::baseline_key` took `crate::context::ToolVersions` (`context` stays
  above) and only serialised it into the key: it takes `&impl serde::Serialize`
  instead; the three tests that built the struct build the same four-field JSON
  object, so the key bytes are unchanged.
- The `compile_fail` doctest in `verify/end.rs` named `relais::verify::CheckEnd`: it now names `greenlift_verify::verify::CheckEnd`, so it fails on the private field and not on a missing crate. The test-name strings in `verify/junit.rs` fixtures are inert parser input and stay.
- A relais test (`context` tests) asserts `baseline_key` over a real `ToolVersions` equals the key over its JSON object, so stored baselines are not retired.
- Nothing else in the three modules names `crate::` outside themselves.

## Non-goals
- No behaviour change, no file split, no rename, no shim.
- `verify/mod.rs` (3451 production non-blank lines), `verify/heavy.rs` and `heavy/tests.rs` stay over 700: listed in t01, split in later stories.

## Code review
- relais: backend, lang:rust, architect (unix, tui left out: no output change, strings and calls move as they were)

## Changes
1. `git mv` the three modules (`crates/relais/src/verify/`, `crates/relais/src/repo.rs`, `crates/relais/src/exhaustion.rs`); into `crates/greenlift-verify/src/` with its `Cargo.toml` and `lib.rs`, and `crates/relais/Cargo.toml` and `crates/relais/src/lib.rs` updated; repoint callers
   (`crate::` / `relais::` to `greenlift_verify`).
2. Gates: `MEMBERS` of `scripts/check-module-cycles.py` gains the crate.
3. One commit for the move and the repoint, as t08 to t15 recorded.

## Verification
- `cargo build -p greenlift-verify`, `cargo check --workspace --all-targets`, `cargo fmt --check`, clippy `-D warnings`: exit 0.
- `cargo test --workspace`: exit 0.
- `cargo test -p greenlift-verify --doc` and the new key test: exit 0.
- Module-cycle script: exit 0.
- `cargo tree -p greenlift-verify --depth 1`: core, policy, admission, ledger, routing and third-party crates only, no `relais`.
- Rebuild after a one-line edit in `verify/` and in `runner/`, t01's method, with `greengate slots` showing no holder, against the 10 s target (pass: at most 10 s; over 10 s is recorded, not a blocker, t18 re-measures).

## Full reviews (reference)
Round 1 (sonnet): all six approve-with-changes; shared asks: pin baseline_key bytes, state the rebuild pass rule, fix the end.rs doctest path. Round 2 backend: approve-with-changes; carried into implementation: a literal key captured from origin/main (the old and new code serialise the same Value, so the equivalence test stands in), tidy the Changes step 1 sentence.

## Observed
- `cargo check --workspace --all-targets` exit 0; `cargo build -p greenlift-verify` exit 0; `cargo fmt --all` clean; module-cycle script: no cycle. `cargo tree -p greenlift-verify --depth 1`: core, policy, admission, ledger, routing, chrono, globset, greenharness-slots, quick-xml, serde, serde_json, toml; no `relais`.
- The commit gate ran the suite green (clippy, fmt, cargo-test). `cargo test -p greenlift-verify --doc`: 1 passed. The key test passed.
- Rebuild after a one-line edit (`cargo build -p relais --tests`, 0 of 3 slots held, load about 5): `verify/mod.rs` 9.8 s, 9.8 s; `runner/mod.rs` 9.0 s.

## Implementation review
- implementation-review: round 1 approve-with-changes (relais still carried `quick-xml` and `globset`, `chrono` lacked a comment, verification recorded loosely: fixed).
- backend, lang:rust, architect: approve, low findings only (literal key from origin/main, the extra `version()`, a doc line on `baseline_key`): carried, deliberate. Delta: approve (the lost `quick-xml` rationale comment is carried, optional).


<!-- panel: repos=relais adds=contract reviewers=backend,lang:rust,architect,po,tui,unix body-sha=3e5d168d5094 -->