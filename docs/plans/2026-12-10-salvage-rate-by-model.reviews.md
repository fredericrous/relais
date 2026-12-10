# relais report shows outcomes by model: reviews

## Full reviews (reference)
- backend (sonnet): r1 approve-with-changes (37k, 45 s): verify source double-counted [high, accepted]; exact pilot counts [medium, accepted]; Corrupt on unparseable reason [medium, accepted, measured 0]; named tests [low, accepted]. r2 approve-with-changes (44k, 15 s): clippy also on greenlift-ledger [low, carried]; compare only `model_outcomes` [low, carried].
- lang:rust (sonnet): r1 approve-with-changes (46k, 56 s): no ledger reader for the verify candidate [high, accepted]; `candidate.index` names the attempt [medium, accepted]; BTreeMap [low, accepted]; missing tests [medium, accepted]. r2 approve-with-changes (51k, 9 s): whole-report cmp is time-stamped, compare `model_outcomes` only [medium, carried].
- tui (sonnet): r1 approve-with-changes (18k, 17 s): row layout and width test [high, accepted]; `unknown` label clash [medium, accepted]; rate with counts [medium, accepted]; map order [low, accepted]. r2 approve-with-changes (22k, 8 s): reason maps BTreeMap too [low, carried].
- unix (sonnet): r1 approve-with-changes (18k, 22 s): clip wide names [medium, rejected: a clipped model cannot be copied; tui's wrap instead]; ordering [low, accepted]; `wc -L` command [low, accepted, scoped to the section]. r2 approve (23k, 11 s): a model name over ~65 chars exceeds 80 [low, carried]; name the `sed` cut for `wc -L` [low, carried].
- codex: not run (programme ticket session).
