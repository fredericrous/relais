---
status: done
branch: prog/relais-modularise/t35-split-programme-crate-files
repos: [relais]
adrs: []
ticket: relais:relais-modularise/t35-split-programme-crate-files
plan-id: p-01MAGSGCJTC3596P2TGWXTQ9YG
---
# Split programme crate files

## Review panel

👉 **Decide:** none — approve if the split moves code without changing a line of it.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, unix, tui (sonnet).
**Changed by review:** ten files, not seven; children import by name (no `use super::*`); `make lint` and the `--list` diff in Verification.
**Verdicts:** 2 approve, 2 approve-with-changes (round 2); 2 carried: run `make lint-windows`; a parent's `use child::*` takes the widest reach of the child's items.

## Picture

```
load.rs (2230) ─> load.rs (~500) + load/{git,branches,...}.rs
same for herdr, budget, drive, parse, graph, claim/store,
reclaim, map_merge, reap;
`pub use child::*` keeps every path
```

Each oversized file keeps its head and its tests; item ranges move into children.

## Goal

Every production file of `crates/greenlift-programme` is at most 700 non-blank lines (tests excluded), with no behaviour change. Ten files are over: `load.rs`, `herdr.rs`, `budget.rs`, `drive.rs`, `parse.rs`, `claim/store.rs`, `graph.rs`, and, past the ticket's 2026-12-16 count, `reclaim.rs`, `map_merge.rs`, `reap.rs`.

## Non-goals

Any behaviour change, renamed public item, or move of tests. Public paths stay: a parent re-exports a child with `pub use child::*` where it has `pub` items, else imports it with `use child::*`. A moved item keeps its reach: private becomes `pub(super)`, `pub(super)` becomes `pub(in crate::programme)`.

## Code review

- relais: backend, lang:rust (unix, tui left out: no CLI change)

## Behaviour

None changes. `cargo test -p greenlift-programme` lists the same tests before and after.

## Phases

- [x] Phase 1 — move item ranges of each file into child modules beside it; children import by name (`use super::{A, b};`), never `use super::*;`, and sibling children form no cycle (the repo's child-cycle check refuses both) (`crates/greenlift-programme/src/programme/load.rs`, `herdr.rs`, `budget.rs`, `drive.rs`, `parse.rs`, `claim/store.rs`, `graph.rs`, `reclaim.rs`, `map_merge.rs`, `reap.rs`, and new files under the directories named after them); the Resolution of the ticket (`docs/programmes/relais-modularise/t35-split-programme-crate-files.md`) lists them

## Verification

`cargo test -p greenlift-programme` passes and its sorted `-- --list` output diffs empty against origin/main's; `cargo build --workspace`; `make lint` exits 0, including the child-cycle check on the programme directory; every `.rs` file of the crate has at most 700 non-blank lines before its unindented `#[cfg(test)]` (an `awk` over `crates/greenlift-programme/src` prints no file).

## Outcome

Observed before the push (commit `c0c9e6edc`):

- Sorted `cargo test -p greenlift-programme -- --list`: 656 lines before and after, `diff` empty. `cargo test -p greenlift-programme`: 623 + 32 passed, 1 ignored (623 + 1 + 32 = 656), 0 failed.
- `make lint` exit 0, ending `CYCLES: none` on the programme directory; `cargo clippy -p greenlift-programme --all-targets --target x86_64-pc-windows-gnu -- -D warnings` exit 0 (one `#[cfg(unix)]` import needed); `cargo build --workspace`, `cargo fmt --check`, `greenspotter check .` exit 0.
- Size: the `awk` over `crates/greenlift-programme/src` prints no file (largest parents `reap.rs` 617, `graph/paint.rs` 607).

## Implementation review

- implementation-review: approve-with-changes, then Delta approve-with-changes on plan bookkeeping only (closed here); the ten `let _ =` discards pre-exist and moved unchanged: `deliberate: pre-existing, a pure move`; candidates ruled.
- backend profile: approve, no findings.
- lang:rust profile: approve-with-changes (doc link fixed; `//!` headers per child `deliberate: a pure move`), Delta approve.

## Decision log

- 2026-12-23: three files past the ticket's seven (`reclaim.rs`, `map_merge.rs`, `reap.rs`) are split too; the Goal needs all ten.
- Four moved functions over 100 lines carry `holds-until: 2027-03-31` waivers (`drive/brief.rs`, `graph.rs`, `graph/paint.rs`, `herdr/pending.rs`).

## Full reviews (reference)

Round 1: backend, rust, unix, tui all approve-with-changes (ten files; child-cycle gate; commands). Round 2: unix approve, tui approve, backend approve-with-changes (add `make lint-windows`, carried), rust approve-with-changes (re-export visibility follows the widest item, carried).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=48fd1deec40c -->
