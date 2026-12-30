# Reviews: takeover from a pushed branch

Round 1 (sonnet-5-6), body 67a09195551d:

- backend, approve-with-changes (70k, 101 s): 1 medium, a `held:` ticket judged again could be
  taken over, accepted; 2 medium, the parked path skips `blocked_by`, accepted; 3 medium, the
  refusals are not verified, accepted; 4 low, remove the pre-takeover build run, rejected: the
  ticket asks for a check that fails without the takeover, and that run was already done.
- lang:rust, approve-with-changes (67k, 141 s): 1 medium, a blocked ticket can start, accepted;
  2 medium, no failing test for the node check, accepted; 3 low, run `drive::`, accepted.
- tui, approve-with-changes (42k, 29 s): 1 medium, the dry-run line is not verified, accepted;
  2 low, a skipped lapsed ticket gets no reason, accepted as a non-goal.
- unix, approve-with-changes (47k, 27 s): 1 low, name the stream and check a dry run, accepted.

Round 2, body 3177fcb2dc37:

- backend, approve-with-changes (62k, 72 s): round 1 resolved but for 3; 1 medium, no test calls
  `kept_back` itself and the released hold has no case, carried into implementation; 2 low, name
  the unmet waits in Behaviour 3, carried into implementation.
- lang:rust, approve-with-changes (49k, 50 s): round 1 resolved; 1 medium, no test fails when the
  pass leaves `kept_back` empty, carried into implementation.
- tui, approve (33k, 18 s): both resolved.
- unix, approve (31k, 17 s): resolved.

Codex, approve-with-changes, same body: 1 medium, a node that takes a ticket back may still hold
an older worktree of it, and the programme skill says to continue in an existing worktree without
first bringing in the pushed tip; carried, and listed in the ticket's leftovers, since it changes
the skill and not the takeover rule.
