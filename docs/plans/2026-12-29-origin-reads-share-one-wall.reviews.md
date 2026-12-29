# Origin reads share one wall: reviews

Round 1 (sonnet): all approve-with-changes.

- backend (64k, 145 s): 1 per-process wall (accepted); 2 single-flight (accepted); 3 tell the origin wall from the gate budget (accepted); 4 define the unread list (accepted); 5 integration bound and dry run (accepted).
- lang:rust (64k, 67 s): 1 single-flight (accepted, via backend#2); 2 tests pin the claims (accepted); 3 typed refusal in `load/git.rs` (accepted); 4 the list leaves skipped checkouts out (accepted, via backend#4).
- tui (41k, 35 s): 1 record skipped checkouts (rejected: they cost no time and may be healthy); 2 split, cap, quote, target a timed-out checkout (accepted); 3 every return path (accepted); 4 the error carries a command (accepted).
- unix (43k, 57 s): 1 single-flight (accepted); 2 skipped as unread (rejected, as tui#1); 3 every return path, before stdout (accepted); 4 quote, timed-out target (accepted); 5 integration assertions (merged into backend#5).

Round 2 (resumed, sonnet): all approve-with-changes, every earlier finding resolved; carried into implementation:

- backend/lang:rust: a read ending with no answer clears its in-flight entry on drop and wakes the waiters; one re-reads under its own gate.
- backend/tui/unix: the command falls back to the first not-started checkout when none timed out.
- tui: the line says others may be unread.
- unix: the integration test asserts the stream and the exit code.

Codex (high effort): approve-with-changes; carried: 1 canonical checkout key across path aliases (medium); 2 busy-time accounting unit tests (medium).
