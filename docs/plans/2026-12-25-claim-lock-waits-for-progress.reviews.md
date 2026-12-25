# Full reviews: claim lock waits for progress

Round 1 (sonnet), every finding accepted and applied:

- backend: approve-with-changes, 65k tokens, 86 s. [high] the forced load and
  the stopped claimants were not defined; [medium] test rows with no input or
  result, no real-directory case; [medium] "2 s" is watched time; [low] the
  picture omitted the 20 s limit.
- lang:rust: approve-with-changes, 50k, 49 s. [medium] nothing notices lost
  progress detection; [medium] only a measurement guards the unsynced write;
  [low] watched time; [low] `enum Sync` shadows the prelude trait.
- tui: approve-with-changes, 35k, 26 s. [medium] one line for a stuck holder
  and for a busy queue; [medium] a silent 20 s wait.
- unix: approve-with-changes, 49k, 54 s. [low] the silent wait; [low] watched
  time; [low] the load is not reproducible.

Round 2 (sonnet), all approve-with-changes, round 1 resolved. Carried into
implementation, no change to the body:

- backend (45k, 35 s), lang:rust (35k, 31 s), tui (41k, 26 s): test both new
  stderr texts, with the negative case (the total ends a wait in which nothing
  was written: no suffix).
- backend: the median claim write is under 10 ms on a quiet disk.
- unix (26k, 18 s): write the waiting line with `writeln!`, its result
  ignored: `eprintln!` panics on a closed stderr.

Codex: not run, usage limit until 2026-12-26.
