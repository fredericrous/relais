# Full reviews: round order reads have a deadline

- backend round 1: approve-with-changes; starvation, cut returns Ok, `driving()`, test, docs. Round 2: approve-with-changes; gh time in the round clock, unmeasured share, untested count line. Final: approve.
- lang:rust: approve-with-changes; `was_cut()` not `Err`, one wall lookup, `Eligible.cut`, tests, docs.
- unix: approve-with-changes; starvation (persisted record rejected), `standings unread` line, one lookup, picture.
- tui: approve-with-changes; say what was not read and how to time it, no misleading lines, doctor reason.
- po: approve-with-changes; per-repository share, `was_cut()`, count unread, help text.
- architect: approve-with-changes; own gate per repository, typed cut, message in `reads.rs`.
- codex: rework; the gate counts busy time, not elapsed (claim corrected); no fairness across rounds (stated).

Carried into implementation:

- gh release refreshes do not count in the round's clock (in the plan's Behaviour).
- the host dry run shows no `timed out after` line, and the PR records its elapsed time.
- a test with four repositories, three hung, for the not-read count line.
