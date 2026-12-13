## Full reviews (reference)

Round 1 (sonnet): backend approve-with-changes (outcome.rs checkbox, resume/nonce rows, closed-pipe row); lang:rust approve-with-changes (tests, settle order, first failure decides; saw the main checkout, not the worktree); tui approve-with-changes (stderr wording expansion, rejected: f101 wording stays); unix approve-with-changes (settle before announcements, panic-101 interim, first failure decides).

Round 2: backend approve; tui approve; unix approve-with-changes (low: extend the exit-1 row with a clause; decide-nonce row, carried); lang:rust approve-with-changes (the `/dev/full` test and outcome.rs edit not yet in the tree at review, now there; router-state and decide-nonce rows carried; settle runs after dispatch returns, single thread).
