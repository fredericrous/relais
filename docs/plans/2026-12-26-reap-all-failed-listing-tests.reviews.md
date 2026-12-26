# Full reviews (reference): reap --all failed listing tests

Plan: [2026-12-26-reap-all-failed-listing-tests.md](2026-12-26-reap-all-failed-listing-tests.md)

## Round 1 (body 0226e42f83c7)

- backend, approve-with-changes (45k, 45 s): [high] `--lib reap` never runs the new unit test, since `mod cli` is in `main.rs`; [medium] the fixture needs a repository or the listing is never called. Both accepted.
- lang:rust, approve-with-changes (50k, 56 s): the same [high]. Accepted.
- tui, approve-with-changes (38k, 30 s): the same [high]; [low] the root is not specified. Both accepted.
- unix, approve-with-changes (40k, 37 s): [medium] without a temporary root the test walks real sibling repositories. Accepted.

## Round 2 (body be7c40ead2f9)

- backend (37k, 19 s), lang:rust (26k, 24 s), tui (10k, 5 s), unix (10k, 6 s): approve; every finding resolved, none new.

## Codex (body be7c40ead2f9)

- approve-with-changes: [medium] with one repository, `failed = ...` in place of `failed |= ...` passes both tests while a healthy repository listed later clears the failure. Carried into implementation: the binary test adds a healthy `beta`, and mutation C replaces `|=` with `=`.
