# Full reviews: Released ticket waits for its due date

Round 1 (sonnet), all approve-with-changes:
- backend (54k, 61 s): [high] no planned test exercises the filling in `pass`. Accepted.
- lang:rust (63k, 143 s): [high] the same; [medium] the date is read twice; [low] the map
  can read as drained. All accepted.
- tui (24k, 28 s): [high] `rearm` promises a start on the next pass; [low] an indented
  reason line under "waits until due". Both accepted.
- unix (29k, 29 s): [medium] the same `rearm` wording, help and skill; [low] assert the
  dry-run line. Both accepted.

Round 2 (sonnet):
- backend (30k, 22 s), tui (16k, 11 s), unix (16k, 11 s): approve, no finding.
- lang:rust (28k, 36 s): approve-with-changes; round 1 resolved. [low] the result line for
  a judgement run still under way also needs the due date. Carried into implementation.

codex: not run. The panel ended on a one-phase fix with one low finding left.
