# Full reviews: A failed release keeps the launch record

## Round 1 (body 721b7a2f11af)

- backend (sonnet), approve-with-changes, 91k, 217 s: 1 high: test the spawn-failure exit and the drive freeing a kept record (accepted); 2 medium: a kept record raises an `Ended` event, state it (accepted); 3 medium: say "record kept" only when the file exists (accepted); 4 medium: a failed shared-hold give-back still returns `Released`, narrow the Picture (accepted); 5 low: the existing test's name (accepted).
- lang:rust (sonnet), approve-with-changes, 56k, 71 s: five findings, each a duplicate of backend 1 to 3 (rejected as duplicates).
- tui (sonnet), approve-with-changes, 45k, 56 s: 1 medium: `release`'s lock-timeout retry drops `--session` (accepted); 2 low: duplicate of backend 3.
- unix (sonnet), approve-with-changes, 69k, 86 s: two findings, duplicates of backend 1 and 2.

## Round 2 (body d2a5cceb8c21)

- backend, approve-with-changes, 30k, 28 s: every round-1 finding resolved; 1 low: name the `--session` retry test and give it a Verification row (carried into implementation).
- lang:rust, approve-with-changes, 38k, 39 s: all resolved; 3 low: name the retry test; the spawn test takes the lock after `hand_over`; test the no-record variant (carried into implementation).
- tui, approve, 23k, 16 s: resolved, nothing new.
- unix, approve, 26k, 20 s: resolved, nothing new.

## Codex (high effort)

- approve-with-changes: 1 medium: a store error does not prove the claim is still held (the claim file is deleted before the audit-log append in `slug_lock.rs`), so the line should say the release could not be confirmed rather than that the claim stays (carried into implementation).
