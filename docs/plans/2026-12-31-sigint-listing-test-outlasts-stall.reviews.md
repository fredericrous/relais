# Full reviews: the SIGINT listing test outlasts a stall

Round 1 (sonnet):
- backend: approve-with-changes (48k, 207 s). Mutation evidence for the
  converted test; a guarded-print mutant; bound "however long": applied. A
  Linux leg on the pull request: rejected, `rnd` mode runs none.
- lang:rust: approve-with-changes (53k, 70 s). Force the signal check to
  true: applied. The plain file's reason: as unix.
- tui: approve (20k, 15 s).
- unix: approve-with-changes (53k, 86 s). Assert exit 1; the plain file's
  reason: applied.

Round 2 (sonnet): backend approve-with-changes (43k, 44 s) and lang:rust
approve-with-changes (34k, 36 s), the same low finding, carried into
implementation: each mutants cell says `exit=0`, the `verdict` job succeeds,
and one cell runs step 2. tui approve (13k, 8 s), unix approve (19k, 16 s).

Codex (gpt-6-astra): approve-with-changes, one medium, carried into
implementation: the lock test bounds its wait and kills its child.
