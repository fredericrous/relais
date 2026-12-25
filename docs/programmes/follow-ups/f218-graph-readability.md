+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# `programme graph` is hard to read on a map with many isolated tickets

## Question

On `docs/programmes/phase8-learner`, `relais programme graph` puts unconnected
tickets on the same row as chained ones (t02 looks linked to t04), 13 isolated
tickets bury the t01..t16 chain, titles are cut at 20 characters, and nothing
explains the columns, lines or glyphs. The person said they did not understand
the tree. Should the graph draw each connected component first, group the
isolated tickets apart, and add a footer legend (columns = depth, line =
blocks, glyphs)?

## Look at

- `crates/greenlift-programme/src/programme/graph.rs` (layout) and `crates/relais/src/cli/programme/graph/view.rs` (footer)
- `docs/programmes/phase8-learner` as the worked example; `relais programme graph docs/programmes/phase8-learner --once --ascii` before and after
- the title cut: whether the column width can follow the terminal width

## Answer looks like

Connected components drawn first, isolated tickets in their own group, a legend
in the footer, titles cut by the available width, with a layout test on a map
that has both chained and isolated tickets. The output on a map with no
isolated tickets stays unchanged.

## Resolution

gist: the graph sets isolated tickets apart in trailing columns and adds a legend line; titles stay cut at the 24-cell node.

- Isolated tickets (no in-programme blocker, blocking no one) leave the depth
  columns for a group of their own after the last connected column, in id
  order, behind a blank gutter. When the graph is split, within a depth the tickets
  of one chain stay together (components ordered by their lowest id). With no split (all
  connected, or all isolated) the frame is as before: pinned by a test.
- A split graph of 9 rows or more gains one `legend:` line above the keys
  (columns = depth, `<id` = blocker not drawn, line = blocks, unlinked group on
  the right, state glyphs), cut in whole items (at 80 columns only `working`
  and `ready` are named; the rest is a follow-up), ASCII under `--ascii`. Its row
  comes off the body, so the minimap of such a frame needs 11 rows.
- Not done, by decision: the column width does not follow the terminal width.
  The 24-cell node is the unit of the scroll, minimap and edge-summary
  arithmetic; widening it would change every printed frame, which this ticket
  says must stay as is. Titles keep their 20-character cut.
- The window follows a worked ticket, else a ready ticket of the chains, never a
  ready one of the unlinked group, so the first screen shows the chains.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f218-graph-readability.md
