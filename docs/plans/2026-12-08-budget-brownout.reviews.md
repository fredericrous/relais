# Full reviews: The tick warns, then downshifts, before it stops

All seats on sonnet. Round 1 sha 783dd21dabed, round 2 sha 04825468e7f1.

## backend
Round 1 (21.5k, 31 s), approve-with-changes: 1 event/state order (accepted); 2 budget arithmetic (accepted); 3 downshift_all verification (accepted); 4 unbounded HELD budget retry (accepted, one relaunch then a model event); 5 route() optional input (dup of lang:rust 1); 6 picture held-budget line (accepted); 7 merge phases 1+2 (rejected: commits in one PR).
Round 2 (28.3k, 17 s): all resolved. Carried: A picture says notional "nothing more" at 100% while Events writes one `over` line; B second-hold count from the launch rows, no new file; C event kind list should name budget_held and budget_downshift_skipped; D runner/attempt.rs missing from the Phase 4 file list; E test that a held run's exit code is asserted.

## lang:rust
Round 1 (23.0k, 27 s), approve-with-changes: 1 RouteInputs.tier_cap, no env read in the routing crate, both clamp sites (accepted); 2 budget_held pure fn in the runner (accepted); 3 cap read at run time (accepted); 4 allow-list tests for ticket and map keys (carried as tests); 5 injected env lookup and clock (accepted); 6 atomic budget.json (covered by unix 2).
Round 2 (29.5k, 16 s), approve-with-changes: all resolved. Carried: 1 [medium] do not remap a held run to exit 5 (BudgetExhausted means the spending ceiling was reached): keep the run's own exit code, the stderr `held: budget` line is the signal; 2 test two consecutive HELD budget launches; 3 test notional at 100% writes exactly one line under 512 bytes and no stop.json.

## tui
Round 1 (17.8k, 24 s), approve-with-changes: 1 shorter held line plus budget_held event (accepted); 2 notional over writes a line (accepted); 3 once-a-day env warning naming the value (accepted); 4 pct/usd/message fields (accepted); 5 a status line (rejected: no status command; start prints the spend); 6 check message text (accepted).
Round 2 (23.7k, 14 s), approve-with-changes: all resolved. Carried: A `orchestrator start` prints step and billing on its spend line; B the held and warning lines are plain text.

## unix
Round 1 (17.7k, 22 s), approve-with-changes: 1 exit code of a held run (accepted); 2 atomic budget.json, never reset on a torn file (accepted); 3 precedence (accepted, env typo stays a warning); 4 --budget-cap validation (accepted); 5 check stderr (dup of tui 6).
Round 2 (23.5k, 17 s), approve-with-changes: all resolved. Carried: 3 an unparsable --ceiling-micros is clap's exit 2 (already so: it is an i64 flag); 6 test the held run's exit and stderr prefix; 7 the once-a-day warning keeps a `warned` day in budget.json.


## codex (gpt, high effort)
approve-with-changes. Applied (high): 1 the run path routes in runner/preflight.rs through RunConfig, candidate.rs is recipe admission and gets no clamp; 2 the real-spend stop is enforced per tick, apart from step rises (re-trip after a lift, retry after a failed stop write); 3 the clamp picks among eligible tiers and blocks on an empty intersection. Carried (medium): 4 the hold day is the day the HELD budget is first observed, not the launch day.

## After codex
backend delta (37k): codex fixes resolved; applied its three patches (held run keeps its own exit code; picture's 100% line; stop-path and clamp verification rows); bound the final body 5eedfbe41161. Carried: the Events kind list names budget_held and budget_downshift_skipped. lang:rust delta (34k): codex fixes resolved; its exit-code finding resolved by the backend patch; carried: cli/plan.rs is preview only, no double clamp.
