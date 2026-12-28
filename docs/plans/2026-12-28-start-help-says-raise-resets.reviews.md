# Full reviews: Start help says raise resets

## Round 1

- backend: approve-with-changes (51k tokens, 115 s). 1 medium: "unaffected" is false for the node that raises. 2 low: the picture shows wrapped help. Both accepted.
- lang:rust: approve-with-changes (40k, 73 s). 1 medium: the test must assert the whole text. 2 low: the picture. Both accepted.
- tui: approve-with-changes (40k, 62 s). 1 medium: state the value and unit, name "the ceiling", spell out the notional case. 2 low: the picture. Both accepted.
- unix: approve-with-changes (46k, 69 s). 1 low: end with "by another node's raise". 2 low: the picture. Both accepted.

## Round 2

- backend: approve-with-changes (25k, 30 s). 1 low: the Goal sentence lacks the same scope. Carried into implementation.
- lang:rust: approve (21k, 27 s). tui: approve (14k, 20 s). unix: approve (12k, 7 s).

## Codex

- approve-with-changes. 1 low: the node that raises resets its step at once; only the others wait for their tick. Carried into implementation.
