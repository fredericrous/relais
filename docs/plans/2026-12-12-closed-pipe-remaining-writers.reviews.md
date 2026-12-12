# Full reviews: closed-pipe-remaining-writers

- tui: approve-with-changes. Test input may print stderr; exit-code wording; Picture fragment; actionable error line.
- lang:rust: approve-with-changes. Share the BrokenPipe rule; pipe mechanism; eprintln can panic; exit on non-pipe error.
- backend: approve-with-changes. Cover `explain`; missing-ledger input; Picture; per-call stderr lines. Round 2: carried a Verification row for the latch, a Picture line for the error path.
- unix: approve-with-changes. Latch after first failure (accepted); nonzero exit on write failure (rejected: follow-up, as decide/feedback); `/dev/full` and `head -1` tests (rejected: not portable to macOS; a unit test over a failing writer replaces them).
