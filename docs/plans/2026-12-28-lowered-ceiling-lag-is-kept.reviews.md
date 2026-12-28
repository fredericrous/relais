# Full reviews: Lowered ceiling lag is kept

## Round 1 (body c86e1dd0e366, sonnet)

- **backend**, approve-with-changes (55k, 89 s): 1 medium, the race also runs the other way: a raise read late enters the steps again for one pass; state it and test it (accepted). 2 low, name the ticket's Resolution in Phase 1 (accepted).
- **lang:rust**, approve-with-changes (60k, 84 s): 1 medium, the test must seed the standing ceiling of 1000 (accepted). 2 low, the trip claim has no test (accepted).
- **tui**, approve-with-changes (27k, 35 s): 1 medium, the help sentence as a second doc paragraph, concrete (accepted). 2 medium, the docs name what a person sees and that no action is needed (accepted).
- **unix**, approve-with-changes (41k, 43 s): 1 medium, a session launched in the lagging pass keeps its model until it ends; say so (accepted, in the docs and the decision log).

## Round 2 (body 7c031d8d562d, sonnet)

Every round-1 finding is resolved. New, all low, carried into implementation:

- **backend**, approve-with-changes (26k, 21 s): 1, the docs give the raise's order too: events first, the `budget step:` line at the next tick.
- **lang:rust**, approve-with-changes (43k, 35 s): 1, the trip case has its own primary and state directory. 2, as backend 1.
- **tui**, approve-with-changes (19k, 31 s): 3, as backend 1.
- **unix**, approve (19k, 32 s): 2, `-h` keeps the option's short line, but its `-h, --help` row gains "see more with '--help'".

## Codex

Approve-with-changes. 1 medium, carried into implementation: a test that hands older figures to `tick_measured` would stay green if `tick_fleet` stopped lagging; run the race through `tick_fleet` with `FakeState::after_next_control_read`, and check that refreshing the figure before `tick_measured` fails the test.
