# Reviews of "Raised ceiling resets steps"

Round 1 (all sonnet), body 938aa086cacb:

- backend: approve-with-changes (60k, 89 s). 1 high: a measure from `normal` pages again, applied. 2, 3, 4 medium:
  the week's share is recorded, an environment figure is no raise, tests go through `tick_fleet`; applied. 5 low: one phase, applied.
- lang:rust: approve-with-changes (58k, 91 s). 1 medium: route through `reset_step`, rejected: `advance` from the held step
  already enters only the steps above it. 2, 3 medium: the share, and asserts on `limit_micros`; applied.
- tui: approve-with-changes (40k, 33 s). 1 medium: name the old figure, applied. 2, 3 medium and 4 low: window lines, a
  `budget_lift` on billed spend, a new `start` line; rejected (unix#3, parity with `start`, outside the ticket).
- unix: approve-with-changes (37k, 47 s). 1, 2, 3 medium: the figure's source, the share, the raising tick's contract; applied.

Round 2, body 4b9d6c4f64f1: lang:rust and tui approve; backend and unix approve-with-changes, both on the wording of
Behaviour 4 (only the tick adds `was`), carried into implementation. backend adds two code notes: replace the step before the
event loop, and use `Ceiling::Reset` on subscription spend.

codex: approve-with-changes. 1 high: a plain `start` must not consume a pending raise, applied. 2 medium: `budget_lift` follows
the effective step and its 5-hour suppression stays, carried into implementation.

backend on the final body 7f379a533935: approve (30k, 30 s).
