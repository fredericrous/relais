# Full reviews: a running session keeps its host place without a claim

## Round 1 (body 39d5f4922b5c)
- backend: approve-with-changes (82k, 96 s). Resumed sessions keep a dead pid in their record (declared a gap); the row's state cannot come from `judge`; missing expired-claim, tombstone and left-out-claim checks; a hung session holds its place (remedy stated). All accepted.
- lang:rust: approve-with-changes (69k, 144 s). `judge` says `ended` without a claim; tests that fail without the change; name `record::read_all` and both warnings. All accepted.
- tui: approve-with-changes (47k, 48 s). `watch` must answer beside a bad record; warning wording; a marked row needs its pid and a line to act on; `docs/cli.md` sentence. All accepted.
- unix: approve-with-changes (45k, 38 s). `watch` must answer beside a bad record; every row carries the mark column. All accepted.

## Round 2 (body 9568401cbb0d)
- backend: approve-with-changes (44k, 49 s). Carried: name the resumed-session exception (code docs and ADR); assert the `unclaimed` line and its absence on an acting watch.
- lang:rust: approve-with-changes (30k, 27 s). Carried: the `repos.json` test expects `ticket closed`; tests for `silent`, the `unclaimed` line, `--end-dead` freeing nothing, and `launches` as a plain file.
- tui: approve-with-changes (35k, 21 s). Carried: the bad-record line says that session's row may be wrong and that `--end-dead` and `--resume` refuse until it reads.
- unix: approve (16k, 11 s).
