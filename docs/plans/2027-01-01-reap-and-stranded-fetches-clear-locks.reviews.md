# Reap and stranded fetches clear their locks: full reviews

## Full reviews (reference)

- Round 1, backend (sonnet): approve-with-changes, 68k, 195 s. #1 routing tests (dup of lang:rust#1); #2 guard test through the binary (rejected: no reap harness, leftover); #3 only Spawn skips (applied, then reversed by codex#2); #4 feature rules and reading() doc (applied); #5 announcement (dup of tui#1).
- Round 1, lang:rust (sonnet): approve-with-changes, 54k, 54 s. #1 routing and real-runner tests (applied); #2 pending-signal closure tests (applied); #3 feature rules (dup of backend#4); #4 announcement (dup of tui#1).
- Round 1, tui (sonnet): approve-with-changes, 39k, 44 s. #1 announcement and reap first-signal line (applied); #2 checkout prefix (applied); #3 lines print under --quiet (applied).
- Round 1, unix (sonnet): approve-with-changes, 64k, 39 s. #1 to #4 duplicates of tui#1, tui#2 and backend#4.
- Round 2: backend, lang:rust, tui, unix all approve-with-changes; lows (announcement indent and prefix, verification test count, phases listing the two stub test files, picture) carried into implementation.
- Codex (high effort): rework. #1 mtime is no ownership (kept: the board fetch's merged rule, a grilling leftover); #2 no sweep on any RunError or a refused group kill (applied); #3 symlinked roots (applied, narrowed to the roots and their parents).
- Delta on the Codex edits: backend, lang:rust, tui, unix approve-with-changes; the hint wording on kept-lock paths (no hint on an own exit or a spawn error; say why and that git may still run) carried into implementation.
