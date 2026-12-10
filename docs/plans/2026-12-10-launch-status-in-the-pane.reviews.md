# Full reviews: Launch status in the pane

All seats ran on sonnet; Codex on gpt-6-astra (`codex exec`, effort high).

## Round 1 (body b426cc5f)

- backend, approve-with-changes (38k, 62 s): 1 remove the record field
  (rejected: the ticket asks for it, and pod actors need a field that
  assumes no local process); 2 stale rows, read after wait/launches
  (accepted); 3 carry the slug across /clear (accepted); 4 state the
  projects-walk cost (accepted); 5 failure-path rows (accepted).
- lang:rust, approve-with-changes (56k, 50 s): 1 orchestrator.rs test
  literal (accepted); 2 named beat function, warn once (accepted); 3 walk
  cost paid by the drive (accepted); 4 token and multibyte label tests
  (accepted); 5 chrono rfc3339 (accepted).
- lang:typescript, approve-with-changes (39k, 50 s): 1 drive/wait/launches
  triggers (accepted); 2 own seq counter (accepted); 3 flag-skipping parse
  (accepted); 4 layers with no view (accepted); 5 failure tests (accepted).
- tui, approve-with-changes (31k, 37 s): 1 stale rows, read age (accepted);
  2 stale note (accepted); 3 unrecorded state (accepted); 4 CJK width test
  (accepted); 5 cut the whole label (accepted).
- unix, approve-with-changes (37k, 42 s): 1 exit-code latch (accepted);
  2 parse rule (accepted); 3 exit 1 wording (accepted).

## Round 2 (body 74ba3153)

- lang:rust approve (61k, 9 s): 6 label test row wording (carried).
- tui approve-with-changes (36k, 10 s): 6 visible old-relais row; 7 label
  row; 8 `--dir` in the stale note (all carried).
- backend approve-with-changes (45k, 17 s): 4 timing bound; 6 label row;
  7 warn-once in Behaviour 4; actor reason in the log (all carried).
- lang:typescript approve-with-changes (47k, 15 s): 6 drive --all/--root
  (carried, then raised to high by unix and applied).
- unix approve-with-changes (49k, 19 s): 4 drive --all/--root (carried).

## Codex (body 74ba3153)

approve-with-changes: 1 [high] ages freeze between events: clock times
instead (applied); 2 [high] rows bound to slug and dir (applied); 3 [medium]
a driver holding no ticket never opens the pane (carried); 4 [medium] order
running rows first before the cap (carried).

## Delta on Codex's edits (body a2efac8a)

rust approve; backend a-w-c (8 TZ and >24 h date, 9 target-switch row,
carried); typescript a-w-c (7 `at * 1000` with pinned TZ, carried); tui
a-w-c (9 date when not today, carried); unix a-w-c (4 drive --all/--root
raised to high: applied).

## Delta on unix's edit (body a85f14b5)

rust approve (66k, 45 s); unix approve (53k, 42 s); typescript a-w-c (7
carried; 52k, 44 s); backend a-w-c (10 a `launches p` read still follows
`drive --all`, carried; 54k, 53 s); tui a-w-c (10 `--flag=value` skips
nothing after it, carried; 41k, 46 s).
