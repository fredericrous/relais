# Full reviews: a hand launch waits for its repository

Every seat ran on sonnet.

## Round 1 (body 1427cb6093b9)

- backend, approve-with-changes (49k tokens, 73 s): [high] pause and ticket state
  read before the wait are not read again; [medium] the holder keeps its
  repository locks through the `starts.lock` wait; [low] a timed-out start wait
  hides the launchers' stderr. All accepted.
- lang:rust, approve-with-changes (54k, 44 s): [high] pause not read again;
  [medium] no test for signals and re-reads; [medium] the helper must not call
  `defer` or `stop_deferring`; [medium] clone time must not count. All accepted.
- tui, approve-with-changes (34k, 31 s): [medium] no `next:` line; [low] one
  waiting line per repository; [low] help states both waits. All accepted.
- unix, approve-with-changes (42k, 51 s): [medium] locks held through the
  `starts.lock` wait; [medium] clone time; [medium] signal tests; [low]
  `relaunch` help. All accepted.

## Round 2 (body 2f2661da913a)

Every round-1 finding resolved, no blocker.

- backend, approve-with-changes (27k, 26 s): [low] read the programme again
  after both waits, before the launch record. Carried into implementation.
- lang:rust, approve-with-changes (27k, 21 s): [medium] test the kill switch
  through `relaunch` too, since a hand `launch` already reads it after the host
  place. Carried into implementation.
- tui, approve (19k, 12 s). unix, approve (26k, 18 s).
