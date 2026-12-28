# Full reviews: one lock around the migrations

Round 1 (body dc1b705ac7c9), all sonnet, all approve-with-changes.

- backend (51k, 83 s): 1 medium, the session lock's vanished holder is unrecorded: accepted. 2 low, state the liveness bound: accepted. 3 low, the key list is incomplete: accepted.
- lang:rust (53k, 44 s): 1 medium, the test does not prove the lock is held across the migrations: accepted (held flag per object, early-unlock mutant). 2 low, a silent wait: replaced by the waiting line.
- tui (33k, 25 s): 1 medium, a waiting primary prints nothing: accepted. 2 low, `schema: db error` has no cause: rejected here, another failure than this race; a leftover to file.
- unix (42k, 27 s): 1 low, a silent wait: accepted.

Round 2 (body 330cc1812c21), all sonnet.

- backend (35k, 31 s): approve-with-changes, round 1 resolved. 1 medium, the early-unlock mutant must sit above 0010, whose own lock prevents the race, or it fails for another reason: carried into implementation. 2 low, the remedy may name another advisory lock's holder: carried.
- lang:rust (43k, 38 s): approve, round 1 resolved.
- tui (26k, 22 s): approve-with-changes, round 1 resolved. 1 medium, a README query filtered on the database and the `schema` key: carried. 2 low, name the `db error` follow-up: carried (the Outcome names it).
- unix (26k, 18 s): approve-with-changes, round 1 resolved. 1 low, the same filtered query: carried.

codex (gpt-6-astra): approve-with-changes.

- 1 medium, prove the lock is free while both serve, and start a third primary uncontended: carried in part. The test takes and gives back the lock from its own connection once both serve; a third primary is left out, since both branches meet the same single unlock.
- 2 low, the 200-run loops are more than needed: carried. Main's race is measured (40 of 40), the new binary runs the same 40.
