+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The graph legend names every state in 80 columns

## Question

At 80 columns the `relais programme graph` legend keeps only the working and
ready glyph names and drops held, blocked, closed and out. Its wording is also
off: `cols=depth` is untrue of the wrapped unlinked columns, and `out` does not
say out of scope. How should the legend read so that every state is named in
80 columns, in both glyph sets?

Filed from the inbox (session 4a8a451a, 2026-12-24, after f218 / #1219); still
true after #1505, which left the legend line as it was.

## Look at

- `crates/greenlift-programme/src/programme/graph/paint.rs`: the legend row.
- `features/work-programme-tickets.md`: the graph rules.
- f218 (`f218-graph-readability.md`) for how the legend came to be.

## Answer looks like

A legend that fits 80 columns with every state named (shorter clauses or a
second legend row), wording such as `left-to-right=blocks` and
`x=out of scope`, and a test at width 80 in Unicode and ASCII.
