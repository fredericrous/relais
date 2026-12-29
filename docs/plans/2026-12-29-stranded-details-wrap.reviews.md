# Full reviews: Stranded details wrap

## Round 1

- backend: approve-with-changes (33k, 42 s). 1 the host check can pass without a wrap: accepted. 2 the width was not stated: accepted.
- lang:rust: approve-with-changes (30k, 34 s). 1 "exactly as today" against collapsed whitespace: accepted. 2 state 74 and test 74 and 75: accepted. 3 the host check: accepted.
- tui: approve-with-changes (46k, 75 s). 1 keep an over-long word whole: rejected, the ticket asks that every detail line fit 80 columns. 2 the host check: accepted.
- unix: approve-with-changes (37k, 47 s). 1 keep an over-long word whole: rejected, same reason. 2 the width: accepted.

## Round 2

backend, lang:rust, tui, unix: approve, no new finding (19k to 22k, 15 to 21 s each).

## Codex

approve-with-changes. 1 [high] count display columns, not characters, with `unicode-width` and `unicode-segmentation`: rejected. Every 80-column rule in this workspace counts characters, the reasons are English and tool output, and the finding would add two dependencies and change the map pane.
