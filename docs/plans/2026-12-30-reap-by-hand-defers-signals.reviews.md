## Full reviews (reference)

Round 1 (sonnet): backend approve-with-changes, 4 findings (45k, 60 s); lang:rust approve-with-changes, 3 (69k, 97 s); tui approve-with-changes, 3 (40k, 34 s); unix approve-with-changes, 3 (50k, 34 s). All applied except tui#2 (no watcher thread: a second Ctrl-C leaves the removal's git running to its end).

Round 2, all approve-with-changes, carried into implementation:
- backend (36k, 47 s): the second map must show no `git` call; add the unit-test Verification row; broken sentence; Code review reason is now shared with the drive's reap.
- lang:rust (53k, 49 s): `list_maps` and cut-load stops have no test of their own (listing-hang test); unit-test row; broken sentence.
- unix (40k, 29 s): broken sentence; unit-test row.
- tui (45k, 30 s): exactly one stderr line, `greenlift: reap: interrupted; this report is partial, run the same command again`.

Codex (high effort): approve-with-changes; #1 high applied (commit point of a removal), #2 medium carried into implementation (a removal test with a group-wide SIGINT). Backend on the final body (sonnet, 30k, 61 s): high resolved; 4 carried (Verification row, --all git-call assertion, Code review reason, Picture labels).
