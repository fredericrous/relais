# Full reviews: Wait for the exit status before reporting

All seats ran on sonnet. codex: not run (ticket agent, the panel is the bound review).

## Round 1 (body 1f7430315641)

- backend, approve-with-changes (33k, 43 s): 1 no pid is not "never started",
  poll EXIT_GRACE (accepted); 2 keep `unix` in Code review (accepted); 3 warn
  on stderr past the bound (accepted); 4 untokened pid rule (accepted);
  5 verification rows measurable (accepted).
- lang:rust, approve-with-changes (48k, 49 s): 1 [high] reap the child in the
  gone-pid test, a zombie passes `same_process` (accepted); 2 test the bound
  (accepted); 3 3 s linger, spawn wait then gate (accepted); 4 untokened pid
  (duplicate, accepted); 5 non-Unix returns at once (accepted).
- tui, approve-with-changes (24k, 21 s): 1 a "waiting" line after 1 s
  (accepted); 2 a warning when a report goes unchecked (accepted; its
  `next:` line dropped, the session has ended).
- unix, approve-with-changes (27k, 35 s): 1 non-Unix (duplicate, accepted);
  2 stderr diagnostic (accepted); Ctrl-C skipping `release_claim` recorded as
  pre-existing.

## Round 2 (body ca111512d2e6)

- lang:rust approve-with-changes (52k, 10 s): 6 "4 pass"; 7 callback in the
  signature; 8 the warning is the caller's (all carried).
- backend approve-with-changes (38k, 16 s): 6 "4 pass"; 7 integration
  paragraph order; 8 warn on every `None` after a report (all carried).
- unix approve (31k, 9 s): 3 "4 pass"; 4 count the loop's passes (carried).
- tui approve (28k, 14 s): no check covers the warning text (carried).
