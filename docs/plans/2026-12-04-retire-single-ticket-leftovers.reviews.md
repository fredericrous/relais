# Full reviews: Retire the single-ticket reservation path

## Round 1 (body e7f9f1876c01, all seats sonnet)

- backend, approve-with-changes (19k, 22 s): 1 placeholders and a plugin exit-2 test (rejected: filled at F3; the new plugin never runs adopt); 2 README grep exclusion (rejected: the paragraph is rewritten); 3 grep other repos for `programme adopt`/`next --claim` (accepted, done); 4 decide `Intent` now (accepted); 5 phase ordering (accepted: one PR).
- tui, approve-with-changes (16k, 16 s): 1 hard removal of `--claim` (rejected: superseded by unix#1); 2 expected outputs and help check (accepted); 3 widen the grep (accepted); 4 old plugin stderr noise (rejected: exit 2 is recorded, nothing drawn); 5 release note names the breaks (accepted).
- unix, approve-with-changes (17k, 16 s): 1 keep `--claim` hidden for a release (accepted); 2 pipe check (accepted); 3 SPEC exit codes (accepted).
- lang:rust, approve-with-changes (27k, 27 s): 1 [high] shared-state takeover branches and helpers in scope (accepted); 2 rewrite reader tests on `SlugLock::reserve_handoff` (accepted); 3 Resolution lists each path's proof (accepted); 4 exit-2 test for `adopt` (accepted; `--claim` keeps its notice test); 5 0.x library break named (accepted); 6 remove `Intent` (accepted).
- lang:typescript, approve-with-changes (32k, 27 s): 1 [high] keep `memory.previous`/`--previous`, list removals (accepted); 2 [high] a no-adopt test (accepted); 3 flat read bound (accepted); 4 typecheck (accepted); 5 README sentence (accepted); 6 cite the old exit-2 test (accepted).

## Round 2 (body b1b45fd76443)

- lang:rust, approve (21k, 11 s): low, use `-w adopt` in the grep (carried).
- backend, approve-with-changes (24k, 14 s): all 5 resolved; medium, the final grep hits the new negative tests: exclude the test files (carried); low, tui code-review reason borderline but holds.
- lang:typescript, approve-with-changes (23k, 14 s): all resolved; low, the cited old test goes with `adoptOnce` (carried); low, the `ADOPT_GIVE_UP_MS` import and gave-up test go too (carried).
- tui, approve (21k, 14 s): low, assert the notice names `relais programme claim <slug> <id>` (carried); low, bare clap message for `adopt` (note only).
- unix, approve-with-changes (21k, 13 s): medium, `| head -1` proves nothing: use `>&-` and `pipefail` with `head -c0` (carried); low, the notice test captures streams apart and compares stdout (carried).

codex: not run (ticket agent session).
