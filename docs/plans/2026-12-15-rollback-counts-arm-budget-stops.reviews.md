# Full reviews: Count the arm's budget stops in the typed rollback

All seats ran on sonnet; Codex on its default model at high effort.

## Round 1 (body 9b90831e9a52)

- backend, approve-with-changes (20k, 21 s): 1 medium observability of the
  counted stops (merged with tui#1); 2 low live-ledger row vs D1 (applied);
  3 low picture misses the rule's path (applied); 4 low Code review reason
  (applied).
- lang:rust, approve-with-changes (21k, 18 s): 1 LedgerError signature; 2
  round trip must build RepairFloor through an exhaustive match; 3 no new
  dependency; 4 worktree_retired fixture; 5 suspended_ms must parse as u64.
  All applied.
- tui, approve-with-changes (16k, 10 s): 1 rendered-note check (applied); 2
  release-note content (applied without the "command to list runs" clause,
  no such command); 3 sqlite command (rejected, duplicate of unix#1).
- unix, approve (16k, 7 s): 1 immutable or .backup read of the live
  ledger (applied).

## Round 2 (body a4b0060abfd1)

- backend, approve-with-changes (28k, 8 s): low, note text vs the check's
  fallback; carried.
- lang:rust, approve-with-changes (24k, 7 s): same, low; carried.
- tui, approve (20k, 5 s): low, a ledger-error row; carried.
- unix, approve-with-changes (20k, 8 s): medium, same note-text
  contradiction; carried: the note text stays unchanged and a missing count
  becomes a follow-up ticket.

## Codex final review (body a4b0060abfd1)

- approve-with-changes. 1 high: counting drawn Sonnet budget stops can move
  the drawn arm to 5 observed runs and switch the baseline, changing the
  median or dropping the cost comparison (typed_rollback.rs:101-112).
  Applied: the baseline's runs are observed with Grandfathered (D4).
  2 medium: keep `live_trial::budget_rule_of_recipe` for `cli/replay.rs`;
  carried into implementation.

## Re-run on the Codex edit (body d6b9de47477d)

- backend, approve-with-changes (31k, 8 s): low, assert the median value and
  the drawn count of 4; low, record the note follow-up. Carried.
- lang:rust, approve-with-changes (27k, 8 s): low, drop the "(Codex, round
  3)" provenance from the body. Carried.
- tui, approve (22k, 6 s): low, a Verification row for D4's test. Carried.
- unix, approve (22k, 10 s): low, the same D4 row. Carried.
