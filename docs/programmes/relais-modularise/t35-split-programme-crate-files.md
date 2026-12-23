+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t33-crate-programme"]
repos = ["relais"]
+++
# Split the production files of greenlift-programme over 700 lines

## Question

t33 moved `programme` into `crates/greenlift-programme` unchanged. Seven production files there are over 700 non-blank lines (t33's own count, 2026-12-16): `load.rs` 1960, `herdr.rs` 1203, `budget.rs` 958, `drive.rs` 946, `parse.rs` 791, `claim/store.rs` 762, `graph.rs` 748. Split each into children so none exceeds 700, with no behaviour change.

## Look at

- `crates/greenlift-programme/src/programme/`, the files named above; t17's Resolution for the report splits.
- The size signal: decisions ADR-0089 (`code.size-signals`); each moved file carries a `holds-until:` waiver only where the size gate asks.

## Answer looks like

Every production file of the crate is at most 700 non-blank lines (tests excluded), `cargo test -p greenlift-programme` passes with the same test list, and the Resolution lists the new files.

## Resolution

gist: ten production files of `greenlift-programme` split into child modules, each at most 700 non-blank lines, no behaviour change.

- **Ten files, not seven:** `reclaim.rs` (909), `map_merge.rs` (857) and `reap.rs` (769) were over too, past t33's count; they are split with the seven.
- **How:** item ranges move into children beside the parent (`foo.rs` plus `foo/<child>.rs`); the parent declares `mod child;` and re-exports with `pub use child::*` (`use child::*` or `pub(crate) use child::*` where the items are narrower), so no path outside the file changed. A moved private item became `pub(super)`, a `pub(super)` item `pub(in crate::programme)`. Children import by name; no `use super::*`, and `check-child-cycles.py` on the programme directory prints `CYCLES: none`.
- **New files** (non-blank production lines): `load/{git 248, branches 282, source 388, checkout 281, origins 484, fetch 219}`, `herdr/{open 291, reap 346, sweep 236, pending 174}`, `budget/{notional 175, launch_choice 220}`, `drive/{rerun 222, store 275, brief 442}`, `parse/map_front 363`, `graph/paint 607`, `claim/store/slug_lock 243`, `reclaim/host 465`, `reap/gates 157`, `map_merge/{entries 184, hunks 245}`. Parents now: `load.rs` 403, `herdr.rs` 266, `budget.rs` 571, `drive.rs` 494, `parse.rs` 443, `claim/store.rs` 528, `graph.rs` 456, `reclaim.rs` 455, `reap.rs` 617, `map_merge.rs` 433.
- **Checks:** the sorted `cargo test -p greenlift-programme -- --list` is identical to `origin/main` (656 tests); `cargo test -p greenlift-programme` passes (623 + 32 passed, 1 ignored); `make lint`, `cargo build --workspace`, `cargo clippy -p greenlift-programme --all-targets -D warnings` (also `--target x86_64-pc-windows-gnu`), `cargo fmt --check`, `greenspotter check .` and `check-module-cycles.py` exit 0. Four functions that the size gate now sees in their new files carry a `holds-until: 2027-03-31` waiver (`drive/brief.rs`, `graph.rs`, `graph/paint.rs`, `herdr/pending.rs`).
