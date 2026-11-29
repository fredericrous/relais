# Relais stall window edges: full reviews


- backend (opus): round 1 approve-with-changes, 6 findings (1 high: check 2 not runnable; 2 medium: check 4 vague, unix dropped wrongly; t35 overlap; lows: env precedence, lossy form), all accepted; 35k, 49 s. Round 2 approve, new low #7 (assert both new message parts) carried into implementation; 40k, 23 s.
- lang:rust (opus): round 1 approve-with-changes, 4 findings (check 2 needs the shell env; keep `OsStr` Debug; assert `Some("5")`; greengate not amont), all accepted; 35k, 40 s. Round 2 approve; 39k, 11 s.
- tui (opus): round 1 approve-with-changes, 4 findings: source flag (rejected, covered by the fixed precedence sentence), exact rerun command (rejected: plugin vs CLI paths differ), whole composed detail (rejected: composition unchanged), "above {window_s} s" (accepted); 33k, 34 s. Round 2 approve-with-changes: lows "later" instead of "once the line moves" and a whole-detail assertion, carried into implementation; 38k, 20 s.
- unix (opus): round 1 approve-with-changes, 3 findings (precedence sentence, `OsStr` Debug, check 2 command), all accepted; 31k, 35 s. Round 2 approve; 35k, 13 s.
- codex: not run.
