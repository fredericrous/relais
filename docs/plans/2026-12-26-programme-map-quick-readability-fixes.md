---
status: active
branch: feat/map-readability
repos: [relais]
adrs: []
plan-id: p-01MAS75NRDTJEPZX026KJSVSK2
---
# Programme map quick readability fixes

## Review panel

👉 **Decide:** none — approve if wider nodes, spaced columns, hidden far-closed work and a cursor panel make the map readable.
📍 relais · 2 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix, game-ux, ux-research (sonnet), codex (gpt).
**Changed by review:** cursor contract (one 5-min idle return, worked changes never steal a selection, key repeat); hidden tickets have no position; column floor and fixed 5-row panel.
📄 Full reviews: [2026-12-26-programme-map-quick-readability-fixes.reviews.md](2026-12-26-programme-map-quick-readability-fixes.reviews.md)
**Verdicts:** final backend approve; 5 seats approve-with-changes; 8 carried; words 1533 → 2008 (×1.31, high fixes only); remove 0, merge 0.

## Context

The person can't read the live programme map (`relais programme graph`, also shown
in the herdr programme tab). On a 200-column pane with 310 tickets (289 closed):

- ticket names are cut to about 12 characters, because `NODE_WIDTH = 24` is fixed
  (`crates/greenlift-programme/src/programme/graph.rs:16`) while about 40% of the
  pane width sits unused;
- every column packs from row 0, so all the nodes crowd the top and the bottom two
  thirds of the pane is empty; edges stair-step between neighbouring columns;
- there is no cursor, so a cut name can never be read in full;
- fold rows (`✓45 t01‥t299`) and closed columns take most of the visible columns;
- the minimap row (`[●◐◐✓✓✓]✓◐·◐`) means nothing at a glance, and working tickets
  are bold but not coloured, so they hardly stand out from held (amber) ones.

This plan is the quick fixes to the current map. It does not add the "quest
log" view; that is a separate, later decision. The person asked for no relais
routing and no programme ticket.

## Goal

On the live map the person can read any selected ticket's name in full in a detail
panel (two rows; a name longer than two pane-widths is cut with `…`), and much more of every name inline, see the chains spread over the pane with
straighter edges, see only the open work plus one hop of closed context, and tell
the states apart by colour.

## Non-goals

- No quest-log/status view and no per-ticket focus graph.
- No "held because…" reason in the panel: `GraphTicket` carries no cause, and
  adding one changes the loader's data. It can come later.
- No glyph changes; colour is the fix for telling states apart.
- `--once` (the printed frame) gets the wider nodes and the spacing, but keeps
  drawing every ticket and has no cursor and no panel.
- No change to how the slots viewer behaves (it only gains match arms for the new keys).

## Code review

- relais: backend, lang:rust, tui (unix left out: no process, file or signal change)

## Picture

Live frame at 76x22, after (illustrates spacing and panel only; at 76 cells rule 1 gives 2 columns):

```
agents-many-nodes ●2 working ◆11 ready ◐8 held ✓289 closed  ? keys

 ✓ t175 How a Substrate op… ┐
                            ├─ ✓ t131 duro-operator q… ── ◐ t126 duro-…
 ● broad Primary name f… 1m ┘

 ✓ t130 duro-app renders… ─── ◐ t279 Decide a home f… ── · t290 Migr…
 ✓ t139 duro-app draws t… ┘

 ● comfy Make the previ… 1m ── ◐ t282 Move the HelmR…

‹ 2 cols ✓41                                         ◆3 · 2 cols ›
─ broad ────────────────────────────────────────────────────────────
● working 1m · broad-primary-name
  Primary name for the shared broadcast layer
  blocked by: —   blocks: t131
↑↓←→ move  Home End  c show closed  f follow  ? keys  q quit
```

The picture shows the chains spread down the pane with a blank row between
them, each ticket on its blocker's row, far closed work gone, the selected
ticket (`broad`, reverse video live) named in full in the panel, and no
minimap row.

## Behaviour

1. **Node width follows the pane.** The visible column count is the number of
   columns that fit at a preferred width of 36 cells (gutter 7), but never fewer
   than `min(3, columns that fit at 24)`, at least 1 and at most the layout's columns. `--once` cannot scroll, so its column count stays
   the number that fit at 24 cells (as today) and only the spare width widens the
   nodes. The node width is then the pane width shared
   out over those columns, capped at 64 cells; at least 24. Narrow panes keep
   working: at width 40, one column 40 wide. The width scroll arithmetic
   (`visible_columns`, `Window`, `focus`) uses this width. Names are cut only at
   the node's right edge, as today, but with roughly 3x the room at 200 columns.
2. **Vertical spacing.** A column whose slots fit the body rows is no longer
   packed from row 0:
   - its tickets are ordered by the average row of their drawn blockers in the
     previous column (ties keep today's order), and each is placed at that
     average row when it is free, else the nearest free row below, else above;
   - in column 0, and between tickets of different connected components in any
     column, one blank row separates the groups when the column still fits;
   - after every column is placed, on the live view only (`--once` starts at the
     top), the whole graph is shifted down by half the
     unused body rows (computed over all columns, not only the visible ones, so
     scrolling never makes it jump).
   A column taller than the body rows spills into sub-columns exactly as today.
   When a column cannot fit with spacing, it packs without the blank rows, then
   as today.
3. **Closed work hidden by default (live only).** The live view's fold (`c`, on
   by default) now hides far closed tickets instead of folding them into a fold
   row: a closed ticket two or more hops from open work is not drawn. A depth left
   empty takes no column, and depths are renumbered so neighbouring columns keep
   drawing their edges. Closed tickets one hop from open work stay, dim, as
   context. The header's `✓N closed` count stays. When hiding leaves nothing to draw, the body says
   `all N tickets closed — c shows them` (ASCII `-`). `c` toggles to show every
   ticket; the footer reads `c show closed` / `c hide closed`. `--once` still
   draws every ticket. The fold row, its `‥` range glyph and the `Fold` type go.
   `Layout::placed` becomes `Vec<Option<Placed>>`: a hidden ticket has no
   position, draws no lane, adds no `◂id` mark and is not counted in the edge
   summary. The unlinked legend follows the drawn tickets.
4. **Cursor and detail panel (live only).**
   - A selected ticket, drawn in reverse video, kept by id across reloads. With
     none chosen it is the follow anchor (the leftmost worked ticket, else the
     leftmost ready one, else the top node of the first column). A selected ticket that a reload or `c` stops
     drawing falls back the same way.
   - `↑`/`k` and `↓`/`j`: the previous/next node in the same visual column. `←`/`h`
     and `→`/`l`: the node in the column to the left/right nearest by row (skipping
     empty columns). `Home`/`End`: the first/last column's top node. The window
     scrolls to keep the selection in view. Moving the cursor makes the view free;
     `f` re-selects the anchor and follows. The idle return does the same after 5 minutes without a key (every move key now moves the cursor), so the panel can be read. A change in the worked tickets does not move the view or clear a selection the person made; it only takes effect while following.
   - The panel sits above the legend and footer when the pane has 16 rows or more:
     always 5 rows: a rule naming the short id; the glyph, state (with its age for a worked
     ticket) and full id; 2 rows for the full name (the second blank if unused); then a line
     `blocked by: <ids>   blocks: <ids>` (in-programme ids; `—` for none; cut
     with `+N` past the width).
   - Below 16 rows there is no panel; the cursor still moves.
   - The pane's idle close (`IDLE_CLOSE`, 120 s with no worked ticket) also waits for 5 minutes without a key, so it never closes under someone browsing (unit test).
   - Ownership: `View` keeps only the selected id. `frame_scrolled` takes it in `Draw`, shifts the window so it is visible, and returns beside the `Window` the neighbours (up, down, left, right) of every drawn node, the Home and End targets and the left it used; `View::press` moves along those, so several arrows read in one chunk (all applied before the redraw) each move one step. A selected id that is not drawn (removed, now far closed) falls back to the anchor, or with no anchor to the first drawn node. Every path that clears `free` (`f`, idle) also clears the selection; `worked_changed` leaves a view with a chosen selection alone.
5. **Per-state colours.** Working: green and bold (new `Style::Green`, `\x1b[1;32m`;
   bold in the mono palette). Ready cyan, held yellow, blocked plain, closed dim,
   out of scope faint, as today. The header's counts take their state's colour.
   Selection: new `Style::Reverse` (`\x1b[7m` in both palettes, nothing unstyled).
6. **Minimap dropped.** The minimap row is gone; the edge summary (`‹ 2 cols ✓41 …
   ◆3 · 2 cols ›`) still counts what each side hides. Its row goes back to the body.
7. **Help and keys.** `?` lists the new keys; the footer lists
   `↑↓←→ move  Home End  c show closed  f follow  ? keys  q quit` (ASCII:
   `arrows/hjkl move …`). In a pane too narrow for it, whole hints are dropped,
   `? keys  q quit` last, so both fit at width 40. The `--once` footer names no
   cursor, panel or `c` key. Wording of the rules in `features/work-programme-tickets.md`
   (the `cli:greenlift programme graph` outcome and the three graph rules) is
   updated to say: wide nodes, spaced columns, hidden far closed work live, a
   cursor and panel, no minimap.

## Phases

- [ ] Phase 1 — layout: width, spacing, hiding:
  `crates/greenlift-programme/src/programme/graph.rs`,
  `crates/greenlift-programme/src/programme/graph/paint.rs`
  (unit tests updated and added there; golden frames under
  `crates/greenlift/tests/` regenerated and read, `crates/greenlift/tests/programme_graph.rs`)
- [ ] Phase 2 — cursor, panel, colours, keys:
  `crates/greenlift-programme/src/programme/graph/paint.rs` (selection, panel rows),
  `crates/greenlift-programme/src/programme/render.rs` (`Style::Green`/`Reverse`),
  `crates/greenlift/src/cli/tui/rows.rs` (`Key::Up`/`Down`, `j`/`k`, CSI `A`/`B`,
  `Style::Green`/`Reverse` SGR),
  `crates/greenlift/src/cli/programme/graph/view.rs` (selection state machine,
  help overlay), `crates/greenlift/src/cli/programme/graph/tty.rs` (passes the
  selection), `crates/greenlift/src/cli/slots/live.rs` (match arms only),
  `features/work-programme-tickets.md`, a fragment under `changes/` from
  `amont changelog new`

## Decision log

- 2026-12-26 — quick fixes only, no quest log yet, because the person asked
  for the quick-fix list first; the quest log stays a proposal.
- 2026-12-26 — far closed work is hidden rather than folded, because the fold row
  (`✓45 t01‥t299`) carried no information the header's count lacks and cost a
  column per depth.
- 2026-12-26 — reverses the 2026-12-19 graph-readability non-goal "no wider node",
  because the fixed 24 cells is the main reason names can't be read.

## Verification

- Phase 1, layout unit tests: a chain of 3 at 120x30 → nodes 36+ wide, the chain's
  rows aligned (each child on its blocker's row), the graph vertically centred;
  two components in one column → one blank row between them; a 60-ticket column
  at height 20 → spills as today; folded live frame on `fold_demo()` → no far
  closed ticket drawn, no empty column, neighbouring edges drawn.
- Phase 1, real map: `relais programme graph --once --width 200 --height 40` on
  `homelab/docs/programmes/agents-many-nodes` → rows spread, no line wider than 200; `--ascii` → pure ASCII.
- Phase 2, view unit tests: ↓ then → with no redraw between them moves the selection two steps; selection
  survives a reload by id; `f` re-selects the anchor; idle 5 min re-follows; a worked-set change keeps a chosen selection; the
  panel shows full name, `blocked by`, `blocks`; no panel at height 15; with ASCII glyphs the panel, footer and help overlay are pure ASCII apart from ticket names.
- Phase 2, live run: the map in a herdr pane on agents-many-nodes (tmux
  `capture-pane -e` for colours) → working ticket green, the selection reverse video,
  arrows move it and the panel names the full ticket; in a 200x40 pane the share of drawn open names ending in `…` is lower than on main, both reported; `c` shows/hides closed work.
- Unit tests also cover: column count and node width at 40, 76, 100, 200; the
  style of each state and of the selected node; `sgr` for Green and Reverse in
  Colour and Mono; `parse_keys` for `j`, `k`, CSI and SS3 `A`/`B`; the window
  following a selection past its edge; a hidden blocker drawing no edge.
- Run `cargo test -p greenlift-programme --lib`, `cargo test -p greenlift --lib --bins` and `cargo test -p greenlift --test programme_graph` explicitly and record the results: the commit gate skips tests in this repository's `rnd` mode.

<!-- panel: repos=relais adds=screen reviewers=backend,lang:rust,tui,unix,game-ux,ux-research,codex body-sha=c18ab8d214e5 -->
