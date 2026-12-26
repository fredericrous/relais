# Full reviews: Take test leases while no child starts

Panel seats ran on sonnet; Codex on its default model at high effort. Round 1
read body 2c13247047de, round 2 fc5107b588a1, the delta after Codex 0009fcaeaaff.

## Round 1

- **backend**, approve-with-changes (42k tokens, 74 s): medium, the new test's
  time under load is not recorded; low, nothing checks the single-helper rule;
  low, Phase 1 does not name the ticket file. All accepted.
- **lang:rust**, approve-with-changes (31k, 39 s): low, no run time for the new
  test; low, the single-helper rule is a convention only. Both accepted.
- **tui**, approve-with-changes (19k, 15 s): low, a failed spawn names neither
  program nor caller; low, the `Waiting` panic does not name the busy lock. Both
  accepted.
- **unix**, approve (21k, 23 s): low, the load harness is prose only. Accepted.

## Round 2

backend (17k, 18 s), lang:rust (23k, 20 s), tui (17k, 9 s) and unix (12k, 8 s):
approve, every finding resolved.

## Codex

approve-with-changes: high, the stop guard was installed after the threads
started, so a panic between the two would hang the scope; medium, use
`scripts/under-load.sh` and judge by exit status. Both applied.

Delta, **backend** alone: approve, both resolved (19k, 16 s).
