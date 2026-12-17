+++
type = "task"
mode = "afk"
status = "open"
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
