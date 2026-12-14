# Reviews: relais ports build, PR 1

Round 1 (all approve-with-changes, applied by hand): the dependency grep searched the wrong string (all six); busy and constraint flags unpinned (po high, rust, unix, tui, architect); no named base-versus-head CLI captures (backend, unix, tui); `greenlift-policy` undecided (architect, po, rust); wall-time gate vague (backend, po, tui, rust); no outcome or rollback (po).

Round 2 (backend, approve-with-changes), carried into implementation:
- narrow the `Sqlite(` grep to the error module and ports; add a workspace grep for `LedgerError::` arms outside the ledger;
- add READONLY and CANTOPEN rows to the flag table test;
- check that the ledger diff outside the moved files is only `.db()` insertions plus the two `error::backend` sites.
