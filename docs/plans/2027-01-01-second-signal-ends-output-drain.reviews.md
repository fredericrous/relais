# Full reviews: second signal ends the output drain

## Round 1 (all `approve-with-changes`)
- backend (56k, 77 s): receive before asking the signal; the terminal test could
  pass with no survivor; name each unit case.
- lang:rust (58k, 53 s): the same two; test `collect` and `prompt_delivered`.
- tui (48k, 75 s): the same race; word the partial detail; state the silent wait.
- unix (42k, 55 s): the same race; the same survivor check.

## Round 2
- backend (33k, 24 s), `approve-with-changes`: resolved; carried: the bound is per
  wait (about 150 ms in all); the tui reason in Code review is inexact, since one
  new partial detail is worded here.
- lang:rust (38k, 34 s), `approve`: resolved; the same bound, carried.
- tui (22k, 14 s), unix (29k, 19 s): `approve`.

## Codex
- `approve-with-changes`, carried: a drop guard kills the holder when the test
  fails too, and the holder's life is finite.
