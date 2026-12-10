# Full reviews: A closed pipe ends print_document quietly

## Round 1 (sha 49582230e2fc)

- backend (sonnet, 26k, 26 s): approve-with-changes. 1 blocking `adds=contract` (accepted); 2 high `report runs` through `print_document` (accepted); 3 medium no second object after a failed write (rejected: decision_record.rs:209 makes it deliberate, past the ticket); 4 medium observable unit row (accepted).
- lang:rust (sonnet, 32k, 36 s): approve-with-changes. 1 medium pipe reader dropped before spawn (accepted); 2 low flush case (accepted); 3 low one writer (accepted, dup of backend#2); 4 low note only.
- tui (sonnet, 28k, 37 s): approve-with-changes. 1 medium clap usage errors keep empty stdout (accepted); 2 low partial document deliberate (accepted, dup of unix#3); 3 low contract row (accepted).
- unix (sonnet, 28k, 32 s): approve-with-changes. 1 low one writer (dup); 2 low flush case (dup); 3 low non-closed-pipe failure accepted (accepted).

## Round 2 (sha 600ef65cd403)

- backend (37k, 20 s): approve-with-changes. All round-1 resolved. Carried: Behaviour sentence on `report runs` "already" follows; tui reason in Code review; flush case in the unit row.
- lang:rust (36k, 8 s): approve-with-changes. All resolved. Carried: an integration row in Verification; label change for `report runs` noted for the PR.
- tui (31k, 11 s): approve-with-changes. All resolved. Carried: label change "report runs: writing stdout" → "writing stdout" (kept: one generic writer; recorded); integration row.
- unix (32k, 12 s): approve. Carried: integration row.
- architect (sonnet, 28k, 37 s, first seated round 2): approve-with-changes. Carried: `write_document` returns `io::Result` and `decision_record::write_object` calls it (one rule); `counter::emit`, `programme::print_stdout` later; label change recorded.
- po (sonnet, 29k, 35 s, first seated round 2): approve-with-changes. Carried: the consumer is greenbelay's `retro-weekly.sh`, which reads stdout only on exit 0 and prints the last stderr line (still `relais: <error>`); test asserts `exit` equals the process exit. Not taken: an after-release row (no release in this ticket).
