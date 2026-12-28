# Prune in bounded batches: full reviews

All seats ran on sonnet. Codex: not run (a programme ticket session).

## Round 1 (body 2ee855cb8a99)

- backend, approve-with-changes (40k, 47 s): 1 [high] the newest-row probe by
  `a.id` alone may walk `audit_pkey`; 2 [medium] the size scan should probe per
  resource (`LATERAL … OFFSET 0`); 3 [medium] the new test's gate cost is
  unstated. All accepted.
- lang:rust, approve-with-changes (39k, 80 s): 1 [medium] wall-clock dependence:
  slow the delete with a trigger, shrink the backlog; 2 [medium] nothing fails
  without `LIMIT 100`: assert records per read; 3 [medium] the early stop has no
  guard: a mutation row. All accepted.
- tui, approve-with-changes (21k, 21 s): 1 [low] a full batch's line says more
  is left; 2 [low] the Decision log says what a repeating 57014 means. Accepted.
- unix, approve (27k, 33 s): 1 [low] main's-prune check in a throwaway
  worktree; 2 [low] expect `1 passed`. Accepted.

## Round 2 (body 9c6e63890c37)

- backend, approve-with-changes (34k, 53 s): 1 [blocking] `pg_sleep` rounds a
  per-row 20 µs sleep up to 1 ms (same as lang:rust#1); 2 [high] with `=` the
  planner drops `resource` from the order: use a `>=`/`<=` pair. Both applied.
- lang:rust, approve-with-changes (33k, 31 s): 1 [blocking] the same `pg_sleep`
  rounding, applied; 2 [low] a `success_line` function with a unit test,
  carried into implementation.
- tui, approve (14k, 6 s).
- unix, approve-with-changes (16k, 18 s): 1 [low] 57014 shows in libtest's
  captured output on stdout, not stderr; carried into implementation.

## Final body (276ecdcbfe02)

backend, lang:rust, tui and unix resumed on the final body: all approve, no
new findings.
