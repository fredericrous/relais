# Release fabric.9 and pin it: full reviews

## Round 1

- **backend** (sonnet), approve-with-changes, 43k tokens, 58 s.
  1. [high] #33's audit expiry deletes data, unstated; save rows, verify, note in Rollback. Accepted, applied.
  2. [medium] "fabric.8 never reads the index" unsupported. Accepted, applied.
  3. [medium] the pre-roll check (small table, no transaction holding `audit`) was dropped. Accepted, applied.
  4. [medium] a partly failed release has no path: go to `FABRIC_N` 10. Accepted, applied.
- **platform** (sonnet, slice Phase 3), approve-with-changes, 34k tokens, 38 s.
  1. [high] the same irreversible delete. Accepted (backend#1's patches).
  2. [medium] verify the expiry by log lines and counts. Accepted, folded into backend#1.

## Round 2

- **backend** (sonnet), approve-with-changes, 25k tokens, 26 s. Round 1: 4 of 4 resolved.
  1. [low] a prune between the export and the comparison also deletes audit rows; count `pruned` lines apart. Carried into implementation.
- **platform** (sonnet, slice Phase 3), approve, 22k tokens, 29 s. Round 1: 2 of 2 resolved.

## Codex (final)

- approve-with-changes.
  1. [medium] the roll has no deadline or recovery trigger (a stuck schema-lock holder). Carried into implementation: Ready within 5 minutes, else capture logs and revert.
  2. [medium] probes are unauthenticated; check an authenticated read through each listener. Carried into implementation.
