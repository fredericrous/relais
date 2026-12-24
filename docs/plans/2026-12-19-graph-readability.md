---
status: done
branch: prog/follow-ups/f218-graph-readability
repos: [relais]
adrs: []
ticket: relais:follow-ups/f218-graph-readability
plan-id: p-01MA6P3JV0KVE8S1ZAVAJ3774M
---
# Programme graph readability

## Review panel

👉 **Decide:** none — approve if a split layout plus one legend line is enough, with titles left at 24 cells.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** verification made observable; legend row, minimap and height rules fixed; Phase 2 merged into Phase 1.
**Verdicts:** round 1 4 approve-with-changes; delta 2 approve, 1 approve-with-changes, applied after (no round 3); words 253 → 810.

## Goal

`relais programme graph` on a map with many isolated tickets (phase8-learner)
shows the connected chain first, the unlinked tickets apart, and says what the
columns, lines and glyphs mean.

## Non-goals

No change to the live viewer's keys. No wider node: the 24-cell node is what
the scroll, minimap and edge-summary arithmetic and every existing frame rest
on, and the ticket requires a map with no isolated tickets to print as before.

## Code review

- relais: backend, lang:rust, tui (unix left out: no process or file change)

## Behaviour

- A ticket is isolated when `blocker_indexes` gives it no blocker and no ticket
  lists it as a blocker, judged before folding. A ticket whose only blockers
  lie outside the programme is isolated too, though it keeps its `◂id` mark.
- When the graph is split, tickets within a depth are ordered by connected
  component (the component holding the lowest id first), then id, so a
  chain's rows stay together. Without a split they stay in id order.
- When the graph holds both isolated and connected tickets, the isolated ones
  leave the by-depth loop and take trailing columns after every connected
  column, in id order, `depth` 0, no lane into the first of them (so its
  gutter is blank). Far closed isolated tickets still fold, inside that group.
  Each takes one 24-cell column slot like any other: the group wraps into
  sub-columns by body rows as every column does, and the window scrolls.
  All connected or all isolated: layout unchanged.
- When that split exists and the frame is 9 rows or more (`LEGEND_MIN_HEIGHT`),
  one plain-text legend line beginning `legend:` (no ANSI, stdout only) sits above the key footer:
  columns = depth, line = blocks, `◂id` = blocker not drawn, the unlinked group
  is on the right, then the state glyphs; the cut keeps columns, line, `◂id` and the unlinked clause first and drops the glyph list first, whole `glyph=meaning` items only. It comes from a `GlyphSet` method,
  so `--ascii` stays pure ASCII, and is cut to the width in priority order. The
  split is known from the input alone, so the legend row is subtracted from the
  body rows before the layout and the minimap check; at 9 rows the legend takes
  the row, and the minimap threshold (10 rows) is measured on the body rows left after the legend, so a split frame shows the minimap from height 11.
- Without a split the frame is byte-identical to today's.
- A ready ticket of the unlinked group is not the one the window follows, so the first screen shows the chains.
- Titles stay cut at the 24-cell node, and the legend does not say otherwise.
- Non-goal: no hidden-columns cue in this change.
- Frame height is the existing `--height`, `LINES`, terminal size, default order; the test sets it explicitly. A closed pipe on `--once` is as today.

## Picture

```
before                      after
col1    col2                col1    col2    col3 unlinked
t01 -+- t03                 t01 -+- t03     t05
t02 -+  t04                 t02 -+  t04     t06
t05                                         t07
t06  (all depth 0)          legend: ... (own row, full width)
```

Isolated tickets (t05..) leave the chain's column and form their own group.

## Phases

- [x] Phase 1 — layout, legend and ticket resolution: `crates/greenlift-programme/src/programme/graph.rs`, `crates/greenlift-programme/src/programme/graph/paint.rs` (the legend, after the rebase onto the t35 split), `crates/relais/src/cli/programme/graph.rs`, `features/work-programme-tickets.md`, `docs/programmes/follow-ups/f218-graph-readability.md`

## Verification

Frame tests, input → expected → actual:
- Chain of 3 plus 4 isolated tickets: isolated ids in trailing columns in id order, legend present, blank gutter before them.
- Three chains sharing depths, ids interleaved (a1, b1, a2, b2): rows of each chain contiguous, which an id-only sort would fail.
- Isolated group larger than the body rows, with a far closed isolated ticket: wraps into sub-columns, the closed one folds inside the group.
- All connected, and all isolated: identical, up to the pane's trailing padding, to frames captured as checked-in expected strings from the code before the layout change, no legend.
- Heights 8, 9 and 10 with a split: legend absent at 8, present at 9 and 10; with a split the minimap is absent at 10 and present at 11; an unsplit frame keeps it at 10.
- `--once` piped to `cat` with no height set: legend present (default rows), and the test asserts the default row count is at least `LEGEND_MIN_HEIGHT`.
- The legend method is tested on both `GlyphSet` variants: the ascii one is `is_ascii()`, both name every drawn state glyph.
- `--ascii` with a split is pure ASCII; every line fits 40 and 80 columns; at 40 the depth and unlinked clauses stay and at 30 the depth clause, the glyph list dropping first, whole items only.
- A ticket with only an outside blocker is isolated and keeps its mark.
- A scrolled frame with the isolated group off-screen: edge summary and minimap count it.
- `relais programme graph docs/programmes/phase8-learner --once --ascii` before and after, recorded in the plan: after = chain columns first, isolated tickets in trailing columns, one legend line, pure ASCII, within the width; an unsplit map diffs empty.

## Outcome

Observed (`relais programme graph docs/programmes/phase8-learner --once --ascii`):
before, the chain t01..t04 shared rows with t02..t17 in column 0 and no legend
(17 rows of nodes, `v2 2 cols >>`); after, the first screen shows the chain
t01 -+- t03 / t04 and the 13 isolated tickets sit in trailing columns
(`+1 ~1 v12 3 cols >>`), pure ASCII, with one `legend:` line. Frame tests: split
map, all-connected and all-isolated unchanged (frames captured from the
pre-change code and compared with trailing padding trimmed), heights 8..11,
widths 40..129 in both glyph sets, wrap and fold inside the group, scrolled
frame counts, window follow; `cargo test -p greenlift-programme` passes.

## Decision log

- Review round 1 asked that a ready isolated ticket not anchor the window (Behaviour line added after the panel); features/work-programme-tickets.md gained the matching rules.

## Implementation review

- implementation-review: approve-with-changes; plan ticked, default-height test, chain-order test, scrolled-frame test, legend wording fixed; trimmed compare deliberate: lines are padded to the pane width.
- backend, lang:rust, tui: approve-with-changes; chain test, one `split_of`, ready isolated ticket not followed, legend order fixed; legend wording kept deliberate: terse by design.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=69a51441cd33 -->
