# Full reviews: The programme scan runs its git calls through a bounded pool

## backend (sonnet)
Round 1 approve-with-changes (20k, 27 s): summary path untested (accepted); noisy hook timing (accepted, ten interleaved runs); Code review reasons (rejected: the line is plan-panel --code-review's output); barrier test (accepted).
Round 2 approve-with-changes (30k, 16 s): exit status worded two ways; wall-time check without tolerance; seam rather than setrlimit in tests — all low, carried into implementation.
Delta after codex approve-with-changes (33k, 10 s): both codex fixes resolved; low: `may_hold_programmes` can read OutOfFiles as "holds none" (carried); round-2 lows still carried.

## lang:rust (sonnet)
Round 1 approve-with-changes (20k, 26 s): EMFILE detected on RunError before stringify, seam test (accepted); exclusive drain-runner (accepted); sizing hazards: saturating_sub, RLIM_INFINITY, /dev/fd (accepted); peak flake (duplicate of backend); minimal unsafe with SAFETY (accepted, no edit).
Round 2 approve (25k, 8 s): low: the ulimit-20 pilot checks a prefix (carried).
Delta after codex approve (27k, 6 s): low: keep the drain-run closure to spawn and wait only (carried).

## tui (sonnet)
Round 1 approve-with-changes (17k, 16 s): summary names paths and remedy (accepted); exit and --json (accepted); stream ordering (accepted); wall time at low limits (accepted); plain text (accepted).
Round 2 approve-with-changes (21k, 9 s): low: 80 columns, paths on indented lines; ulimit-20 prefix (carried).

## unix (sonnet)
Round 1 approve-with-changes (17k, 23 s): stream and exit (accepted); saturating sizing (accepted); setrlimit raise (decided: not done, Decision log); /dev/fd minus one with fallback (accepted); RAII permit (accepted); drain wait timeout (rejected: holders bounded by GIT_TIMEOUT).
Round 2 approve (22k, 11 s): lows: panic-drain test, prefix match, drop "before the rows" (carried).

## codex
approve-with-changes: [high] fetch_origin's failure path calls the gated lock_files while holding the fetch permit, a deadlock on a one-permit gate (accepted, applied); [high] discovery helpers read OutOfFiles as an answer and select another source silently (accepted, applied).
