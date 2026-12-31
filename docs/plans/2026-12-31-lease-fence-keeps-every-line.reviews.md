# Lease-fence keeps every line: reviews

## Full reviews (reference)

Round 1, all approve-with-changes (sonnet): backend (48k, 67 s; #1 remove the
`lineOf` half, accepted; #2 narrow the Goal under the cut, accepted; #3 run the
real binary with temporary config, rejected: this public build exits 3 on
`shared_state = "external"`), lang:typescript (45k, 72 s; #1 test `lineOf`
fallbacks, moot; #2 singular wording in docs and comments, accepted), tui (26k,
25 s; #1 duplicate of backend#2; #2 sanitise `lineOf`, moot), unix (29k, 28 s;
#1 sanitise `lineOf`, moot). Round 2: all four approve (backend 55k, 7 s;
lang:typescript 50k, 9 s, one low: the `lineOf` comment stays true, carried
into implementation; tui 31k, 6 s; unix 32k, 7 s). codex: not run (ticket
session).
