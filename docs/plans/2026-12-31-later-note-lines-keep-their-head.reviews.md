# Later note lines keep their head: full reviews

## Full reviews (reference)

Round 1: backend approve-with-changes (56k, 68 s), lang:rust approve-with-changes (51k, 65 s), tui approve (40k, 44 s), unix approve-with-changes (43k, 37 s). Taken: take through `say_notes`, generic `headed_lines`, clippy `-D warnings` and a search for leftover `{note}` prints, the reclaim stdout non-goal, the reap printing through `say`.
Round 2: backend approve-with-changes (62k, 13 s), lang:rust approve-with-changes (55k, 9 s), tui approve (45k, 6 s), unix approve (47k, 7 s). Carried into implementation: the picture sentence says "Five callers", four after take moved to `say_notes` (backend#1, lang:rust#1, low).
Codex: approve-with-changes; carried into implementation (medium): a head can itself hold CR or LF (a repository name from a directory basename), which would split a headed line.
