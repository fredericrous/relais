# Failed release keeps hold: full reviews

## Round 1 (sonnet)

- backend: approve-with-changes (74k, 178 s). 1 high: the event of the ended
  session is offered while the hold is kept; accepted. 2 high: two warnings
  share one head, any stderr line; accepted. 3 medium: the walk test starts with
  the claim file present; accepted.
- lang:rust: approve-with-changes (80k, 90 s). 1 high: name the shared head;
  accepted. 2 medium: the fake's stderr comes from `give_back_shared`; accepted.
  3 low: a task-scope check; accepted.
- tui: approve-with-changes (59k, 62 s). 1 high: exact constant, unrelated
  warnings; accepted. 2 medium: shorten the line; rejected: the drive would
  parse the error out of the text, and the line says the hold ends by itself.
- unix: approve-with-changes (43k, 35 s). 1 high: both warnings; accepted.
  2 medium: search every stderr line; accepted.

## Round 2 (sonnet)

- backend: approve-with-changes (43k, 32 s). 1 high: Phase 1 lacks the live-hold
  condition; accepted.
- lang:rust: approve-with-changes (43k, 56 s). 1 low: the same; 2 low:
  `give_back_shared` becomes `pub(super)`; carried into implementation.
- tui: approve-with-changes (21k, 18 s). 1 low: "once in each pass"; accepted.
- unix: approve-with-changes (29k, 21 s). 1 low: the live-hold condition; accepted.

## Final review

- codex (gpt-6-astra): approve-with-changes. 1 high: each release attempt
  resumes the lease, so a hold that cannot be given back never lapses; accepted,
  `tick::release` joined the phase.
- backend on the final body (60k, 65 s): approve. 1 low: a `Keep` release under a
  task grant no longer extends the task's hold; no change.
