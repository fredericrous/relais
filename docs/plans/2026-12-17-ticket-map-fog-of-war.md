---
status: active
branch: feat/map-fog-of-war
repos: [relais]
adrs: []
plan-id: p-01MA2D23V0WX29ETQ7P7WH1DDN
---
# Ticket map fog of war

## Review panel

👉 **Decide:** none — approve if folding far closed work by default in the live viewer, with `--once` unchanged, is what you want.
📍 relais · 2 phases, one PR · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-5); codex: not run.
**Changed by review:** minimap/footer drop order fixed; only far *closed* tickets fold; `c unfold` footer feedback, arrow-vs-`c` parser tests.
**Verdicts:** round 2: 2 approve, 2 approve-with-changes; 6 carried; words 1100 → 1346 (×1.22); merge 1 (phases in one PR).
📄 Full reviews: [2026-12-17-ticket-map-fog-of-war.reviews.md](2026-12-17-ticket-map-fog-of-war.reviews.md)

## Picture

```
 agents-many-nodes ●1 working ◆16 ready ◐12 held ✓254 closed ? keys
 ✓31 t06‥t133          ✓ t136 Bound eph…      ● t281 ◂t269 Migra… 26m
                    ┌─ ✓ t138 Build and… ─┬─ ◆ t282 ◂t269 Move the …
 ✓ t131 duro-oper… ─┘  ✓22 t142‥t280     └─ ◐ t279 Decide a home…
 ‹ 2 cols ◐1 ✓40                              ◆3 ◐1 ✓9 4 cols ›
 ✓✓◐[✓●◆]✓✓◆✓
 ←→ scroll  c fold  f follow  q quit
```

The live viewer of a big programme: far closed work folds into one row per column
(`✓31 t06‥t133`), closed blockers of open tickets stay whole, the line under the body
counts what each side hides by state, and the minimap row brackets the window.

## Context

The map (plan `docs/plans/2026-12-16-herdr-programme-map-pane.md`) drew
`homelab:agents-many-nodes` (283 tickets, 254 closed) as a wall of dim `✓` nodes, the 29
live ones lost among them, and `◂ 12` / `4 ▸` said nothing of what was out of view. The
person picked, from a TUI design review, every change below.

## Goal

The live viewer shows the live part of a big programme at a glance: closed work far
from open tickets folds into one row per column, what is off each side is counted by
state, and a minimap row shows where the window sits in the whole graph. `--once`
stays a full ticket-by-ticket record.

## Non-goals

- Follow (`f`) keeps its rule: worked tickets only (the person's answer, 2026-12-17).
- No frontier-only mode, no vertical scroll, no animation, nothing hidden for good.
- No change to the herdr wiring, refresh, or exit codes.
- No cache: distance is one breadth-first pass, O(V+E), per frame (283 tickets here). An
  edge from a fold row to a non-adjacent column becomes a `◂id` mark, as any other.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

- **Distance from open work.** Each ticket gets its hop distance, over in-programme
  blocker edges taken undirected, from the nearest open ticket (worked, ready, held or
  blocked). Only a closed or out-of-scope ticket can be far: at distance ≤ 1 it is *near*,
  at distance ≥ 2 or unreachable it is *far*. An open ticket is never far.
- **Shading.** A far ticket drawn as a node takes a new `Style::Faint`: `\x1b[2;90m`
  (dim dark grey) under `Palette::Colour`, plain dim under `Mono`, nothing under
  `Unstyled` and in `--once` text. Near closed tickets keep `Style::Dim`. Glyphs, ids
  and names are unchanged, so no state reads from colour alone; under `Mono` far and near
  look alike, and the fold rows and edge counts carry the difference.
- **Fold (live viewer, on by default).** Per dependency depth, when two or more far closed
  tickets share it (far out-of-scope tickets stay drawn, Faint), they become one fold row at the top of that depth's column:
  closed glyph, count, first and last short id: `✓31 t06‥t133` (ASCII `v31 t06..t133`),
  in `Style::Faint`. Depths are computed on the whole graph before folding, so columns
  do not move. An edge from a folded ticket to a drawn adjacent target is drawn from the
  fold row; edges into a folded ticket are neither drawn nor marked; a `◂id` mark may
  still name a folded ticket. `c` toggles fold on and off; the toggle does not pause
  follow. `--once` never folds.
- **Edge summary.** The line under the body names what each side hides, by state of the
  tickets in the hidden columns (folded tickets counted by their own state):
  `‹ 12 cols ●1 ◆3 ◐2 ✓74` on the left, `◆3 ◐1 ✓9 4 cols ›` on the right, zero counts
  left out, order `● ◆ ◐ · ✓`. Scroll glyphs become `‹ ›` (ASCII `<< >>`); `◂`/`<`
  keep meaning "blocked by" only. When both sides do not fit the width, counts drop in
  the order `✓`, `·`, `◐`, `◆`; `N cols` and `●` are kept; if even those do not fit, `●` goes, then the line is cut to
  the width, never wrapped (tested at 40, the narrowest pane drawn). Replaces the plan's
  `◂ N … N ▸` / `3 ▸ ●1` decision.
- **Minimap.** A row between the edge summary and the footer, only when some column is
  hidden: one cell per visual column showing its most urgent state (`●` > `◐` > `◆` >
  `·` > `✓` > `×` out of scope, in that state's style; ASCII `* ~ + . v x`), with `[` `]` around the window's columns.
  When the columns do not fit `width - 2`, each cell covers `ceil(columns / (width - 2))`
  columns, and `[` `]` bracket the first and last cells that overlap the window. As the
  pane gets shorter the minimap goes first (height < 10), then the footer (height < 8, as
  today); tests at heights 9, 8 and 7. `--once` prints it too.
- **Keys.** `c` is added to the parser (`Key::Fold`), the `?` overlay
  (`c  fold or unfold closed work far from open tickets; fold ids are first and last, not a range`), the footer
  (`←→ scroll  c fold  f follow  q quit`, reading `c unfold` while folded) and the `--help` text; `relais slots`
  ignores it.

## Phases

- [ ] Phase 1 — layout and frame: distance, far/near, fold slots, `Style::Faint`, edge
  summary, minimap, a `Draw { scroll, surface, fold }` argument (the public `frame()` pins `fold: false`; `Printed` never folds, asserted) to `frame_scrolled` in
  place of more positional ones: `crates/greenlift-programme/src/programme/graph.rs`,
  `crates/greenlift-programme/src/programme/render.rs`; golden frames
  `crates/relais/tests/fixtures/programme_graph/100x12.txt`,
  `crates/relais/tests/fixtures/programme_graph/60x12.txt`,
  `crates/relais/tests/fixtures/programme_graph/40x12.txt` and their test
  `crates/relais/tests/programme_graph.rs`. Unit tests: distance on a chain and a
  diamond; near vs far; fold of two+ far tickets per depth, none for one; columns
  unchanged by folding; edge from a fold row drawn; summary counts and their drop
  order at 40 cols; minimap glyph priority, brackets, bucketing with one cell over several columns; ASCII forms
  (`v31 t06..t133`, `<< >>`, minimap `* ~ + . v x [ ]`; `--ascii` output is pure ASCII);
  `no_line_is_wider_than_the_pane` over fold on and off, both glyph sets.
- [ ] Phase 2 — viewer (lands with Phase 1 in the same PR: `Style::Faint` and the `Draw` signature break the `sgr` match and the `frame_scrolled` callers until it does): `Key::Fold` and `c` in
  `crates/relais/src/cli/tui/rows.rs` (plus `Style::Faint` in `sgr`), the ignored arm in
  `crates/relais/src/cli/slots/live.rs`, `View.fold` (default on) and the overlay line in
  `crates/relais/src/cli/programme/graph/view.rs`, `compose` passing it in
  `crates/relais/src/cli/programme/graph/tty.rs`, `--once` unfolded in
  `crates/relais/src/cli/programme/graph.rs`, key text in
  `crates/relais/src/cli/mod.rs`; release note `changes/map-fog-of-war.md`. Unit tests:
  `c` toggles fold and leaves `free` and `last_key` unchanged (both exhaustive
  matches in `View::press` gain `Key::Fold`); `\x1b[C` and `\x1b[D`, whole and split
  across reads, parse as Right and Left, never Fold, and `C` is ignored; overlay lists
  `c`; `sgr(Faint)` per palette. Integration test in `tests/programme_graph.rs` on a graph
  with three far closed tickets: `--once` draws every id, a live-surface frame with fold
  on shows the fold row.

## Decision log

- 2026-12-17 — Options 1+2+3 of the TUI review, follow unchanged: the person's answers.
- 2026-12-17 — Fold only *far* closed work (distance ≥ 2), keeping closed blockers of
  open tickets as nodes, because their edges are the context the live tickets need.
- 2026-12-17 — Overturns the map plan's "every ticket drawn" for the live viewer only,
  and its `◂ N … N ▸` hidden line; `--once` keeps every ticket.

## Verification

- Phase 1: `relais programme graph --once --no-fetch --width 200 --height 22` on
  `homelab/docs/programmes/agents-many-nodes` (more columns than the 6 a 200-wide pane
  shows) → expected: every ticket of the visible columns drawn, no fold row; the edge
  summary's state counts plus the drawn tickets add up to the header's total; a minimap
  row with `[` `]` around the window → actual: <result>. Same at `--width 40 --height 12`
  and with `--ascii` → expected: no line wider than the pane, no non-ASCII byte under
  `--ascii`, no `\x1b` byte in `--once | cat -v` → actual: <result>.
- Phase 2: live viewer in a terminal (PTY or herdr pane) on `agents-many-nodes` → fold
  rows show by default, the live tickets fit one screen, `c` unfolds and folds back,
  `?` lists `c`, `NO_COLOR=1` still reads (glyphs, counts) → <result>.

## Outcome

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=9e068d73ced1 -->
