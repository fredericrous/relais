# Full reviews: nothing left for the person

## Full reviews (reference)
- backend (sonnet): r1 approve-with-changes, 8 findings (22k, 28 s); r2 approve-with-changes, 2 low (31k, 14 s); codex delta approve-with-changes, 3 medium 1 low (36k, 19 s).
- lang:rust (sonnet): r1 approve-with-changes, 7 findings (27k, 25 s); r2 approve, 2 low (36k, 12 s).
- architect (sonnet): r1 approve-with-changes, 5 findings (23k, 21 s); r2 approve, 2 low (28k, 10 s).
- po (sonnet): r1 approve-with-changes, 4 findings (17k, 17 s); r2 approve-with-changes, 2 medium (22k, 10 s).
- tui (sonnet): r1 approve-with-changes, 5 findings (18k, 15 s); r2 approve-with-changes, 1 medium 1 low (23k, 13 s).
- unix (sonnet): r1 approve-with-changes, 5 findings (19k, 19 s); r2 approve-with-changes, 2 low (24k, 12 s).
Carried into implementation:
- Name the ticket heading `leftovers:` (not `left:`); the launch brief gets the sorting without the closing `left:` sentence (backend d1).
- Add `crates/relais/src/cli/programme/drive.rs` (`Said` construction) to Phase 2 and Files (backend d2).
- An unreadable full answer ends `left: unread`, recorded as `left_missing`; baseline counts answers over 6,000 chars (backend d3); split the long `Done` bullet (d4).
- `left_checked` is set where `drive.rs` builds the fold event, never at read time (backend A, rust, unix 2).
- Surviving rework is held as today, with no hitl ticket (backend B).
- `left:` grammar: ids comma-separated, optional spaces around `;`, the Picture's line and a two-id line as fixtures (tui 1-2, unix 1, architect 6).
- Write the baseline into the PR body; report `left_missing` over `left_checked` folds (po 5-6).
- `LEFTOVERS_RULE` passed as a `format!` argument; parse_left shares parse_drift's reader; brief size measured (rust 7, architect 4, backend 8).

- codex: approve-with-changes, 2 high (ticket-session ownership vs filing; 6,000-char answer tail), both applied.
