# Full reviews: relais counts a warn pass's exit 4 as a pass

All seats ran on opus. Round 1 on body 07c3dd3c84e1, round 2 on 45d2d7d3eb2d,
final on de978e6d0539.

## backend

- Round 1, approve-with-changes (48k, 83 s). #1 high: no present profile
  stamps a warn push gate, so the ship-before-#566 ordering is not needed
  (accepted: Goal reworded, Phase 2 order dropped). #2 high: the pass rides on
  greengate's report text; justify over a stamps state, add holds-until
  (accepted, Decision log). #3 medium: `retryable`, `complete_failing_tests`
  bypass `failed()` (retryable accepted via lang:rust#1; the JUnit one
  rejected: stamp commands declare no JUnit). #4 medium: nobody sees an exit 4
  counted a pass (accepted via the tui event field). #5 low: seat unix, tui
  in Code review (accepted). #6 low: scan only the trailing report block
  (rejected: conflicts with lang:rust#4; unix#2 makes the whole-log scan safe).
- Round 2, approve-with-changes (55k, 30 s): all resolved; two lows carried
  (the id filter applies to both kinds of line, as the code does; note the
  plugin/binary skew in Rollback).
- Final, approve (64k, 18 s): the TS edit resolved; low: the local
  `checkFailed` const in `closeStep` shadows the export (renamed in code).

## lang:rust

- Round 1, approve-with-changes (48k, 51 s). #1 high `retryable` reads
  `ended` directly; #2 medium the other `CheckOutcome` literals; #3 low the
  `stamp_gaps` signature; #4 low read `log_bytes`, not the 64 KiB tail. All
  accepted.
- Round 2, approve (53k, 13 s). Final, approve (55k, 9 s): check the
  `passed_under_warn` wire key and its omission when empty.

## lang:typescript

- Round 1, approve-with-changes (34k, 48 s). #1 high pane.ts judges failure
  by `exit !== 0` at two sites (accepted: one exported `checkFailed`). #2
  medium how the field reaches `Check` (implemented as written). #3 medium the
  test must close the step and cover `[]` (accepted).
- Round 2, approve (36k, 11 s).

## tui

- Round 1, approve-with-changes (47k, 66 s). #1 high the pane shows
  `FAIL … exit 4` for a pass (accepted: optional event field, no FAIL). #2 low
  covered by #1.
- Round 2, approve-with-changes (52k, 17 s): pane.ts sites (raised as high by
  lang:typescript, applied there).
- Final, approve-with-changes (55k, 9 s): low, name `pane.ts:485` too
  (carried; the code routes it through `checkFailed`).

## unix

- Round 1, approve-with-changes (33k, 42 s). #1 high the deferred line reads
  `— not stamped` with no colon; #2 medium only whole lines whose id is a gate
  named in argv count. Both accepted.
- Round 2, approve (37k, 13 s), low: name the `pre-commit-` id too (carried;
  the code accepts both). Final, approve (40k, 10 s).

codex: not run (programme ticket agent).
