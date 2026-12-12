---
status: done
branch: prog/relais-modularise/t28-split-seats
repos: [relais]
ticket: relais:relais-modularise/t28-split-seats
adrs: [ADR-0089]
plan-id: p-01M9NJJ03VBY0BYD67P4F4D7TV
---
# Split the seat book's settle store out of seats.rs

## Review panel

👉 **Decide:** none — approve if moving the settle file's format, read and write behind `load`/`save` is the right hide.
📍 relais · 1 phase · 1 PR · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** `load`/`save` signatures and `pub(super)` visibility stated; `save` owns the empty-list branch; store unit test and log-literal diff added.
**Verdicts:** round 1 tui approve, three approve-with-changes; round 2 rust approve, backend approve-with-changes; 2 low carried; words 374 → 511 (×1.37, verification and signatures); remove 0, merge 0.

## Picture
```
 seats.rs (the book: leases, sync, renew, flush)
    |  load(path) / save(path, settles)
    v
 seats/settle_store.rs (seat-settles.json: rows, kinds, read, write)
```
`seats.rs` keeps the book and asks the store to load and save; the store owns the file's shape.

## Goal

`crates/relais/src/coordinator/seats.rs` has 909 non-blank production lines
against the 700 of relais-modularise. It does two jobs: the seat book (leases,
reservations, the sync and renew passes, the flush of waiting settles) and the
settle store (the `seat-settles.json` file: its format, its read and its
write). Move the second into a child module `seats/settle_store.rs`. After the
split `seats.rs` no longer knows the file's row types, the holder-kind names or
the JSON shape; it asks the store to `load` and `save` a `Vec<PendingSettle>`.
That is the hidden decision (ADR-0089), not a line move.

## Non-goals

- No behaviour change: same log lines, same file bytes, same 0o600 mode.
- No change to public paths: `settles_path`, `waiting_settles`,
  `WaitingSettle`, `WaitingSettlesError`, `SeatBook` and `LogSink` stay
  reachable from `coordinator` as today (re-exported from `seats`).
- No test deleted or renamed. `seats/tests.rs` keeps its place (it drives the
  `SeatBook`); a test that only needs the store may stay there.

## Phases

- [x] Phase 1 — move the store: `crates/relais/src/coordinator/seats.rs`, `crates/relais/src/coordinator/seats/settle_store.rs`, `crates/relais/src/coordinator/seats/settle_queue.rs`.


1. Create `seats/settle_store.rs` holding `SETTLES_FILE`, `settles_path`,
   `WaitingSettle`, `WaitingSettlesError`, `waiting_settles`,
   `SettleFileError`, `PendingSettle`, `SettleRow`, `ReservationRow`,
   `SettleFile`, `kind_name`, `kind_from`, and two functions the book calls:
   `load(&Path) -> Result<Option<Vec<PendingSettle>>, SettleFileError>`
   (`Ok(None)` is a missing file) and `save(&Path, &[PendingSettle])`, which
   owns both branches of the write: an empty list removes the file (NotFound
   is Ok), otherwise an atomic write at mode 0o600. It returns how many
   settles could not be saved plus the I/O result. `PendingSettle` (fields
   included), `SettleFileError`, `load` and `save` are `pub(super)`; the row
   types, `SettleFile` and the kind helpers stay private to the store.
2. `seats.rs` declares `mod settle_store;`, re-exports the public names,
   imports `SETTLES_FILE` for its tests, and calls `load` and `save`. The
   book logs the "cannot be saved" line first, from the count, then matches
   the result, so line order is unchanged. The unreadable-aside rename and
   every log line stay in the book.
3. Remove the `holds-until` waiver on line 1.
4. Size: about 250 non-blank lines move. If `seats.rs` still measures 700 or
   more, move another cohesive block and say so in the PR.

### 🧑 Your steps

None.

## Verification

- A new unit test in `settle_store.rs`: save then load round-trips, an empty
  save removes the file, the mode is 0o600, an unknown holder kind errors.
- The log-message string literals of the old `seats.rs` and of the new
  `seats.rs` plus `settle_store.rs`, sorted, diff empty.
- `cargo fmt --check`, `cargo check --all-targets`, `cargo clippy` clean.
- `python3 scripts/check-module-cycles.py` and `python3
  scripts/check-child-cycles.py crates/relais/src/coordinator` exit 0.
- `cargo test -p relais coordinator::seats` passes with the same count as on
  origin/main.
- Production non-blank lines of `seats.rs` and `settle_store.rs` are each
  under 700 (measured with `production_lines`).

## Code review
- relais: backend, lang:rust (no message, flag or help change: tui, unix and po left out)

## Full reviews (reference)

Round 1: tui approve; backend, rust, unix approve-with-changes (all applied). Round 2: rust approve; backend approve-with-changes, two low notes carried into implementation: add a pre-split JSON fixture case to the store test; panel line wording. Carried: save returns `(usize, io::Result<()>)`.

### Outcome
Step 4 fired: the store alone left `seats.rs` at 722, so `Pass` and the settle
queue methods of `Book` (`push_settle` to `flush_settles`) moved to
`seats/settle_queue.rs` as an `impl Book`. Result: 485, 209 and 247 non-blank
production lines.

### Observed
- Test count: `cargo test -p relais --lib coordinator::seats` 35 passed, 0 failed (30 on origin/main plus 5 new store tests).
- Log literals: sorted string literals of origin/main `seats.rs` and of `seats.rs` + `settle_store.rs` + `settle_queue.rs` diff empty (24 each).
- `cargo fmt --check`, `cargo clippy --all-targets`, `scripts/check-module-cycles.py` and `check-child-cycles.py crates/relais/src/coordinator` exit 0.
- Production lines: 485, 209, 247 (all under 700).

## Implementation review
- implementation-review (opus): round 1 and delta approve-with-changes; bool helper, doc link, test assertions fixed, plan ticks and observations recorded; test variable name `ticket` kept `deliberate: test-local, avoids a third round`.
- backend: approve-with-changes; unsaveable test added; log order and comment wrap `deliberate: harmless, moved unchanged`.
- lang:rust: approve-with-changes; doc link fixed; the rest `deliberate: behaviour matches old code`.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=ed94a500330b -->
