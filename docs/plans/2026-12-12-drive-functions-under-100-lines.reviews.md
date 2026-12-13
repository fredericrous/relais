# Full reviews: drive functions under 100 lines

Round 1 (sonnet): backend approve-with-changes (verification not observable; order of effects); lang:rust approve-with-changes (signatures, test coverage, redundant `status` argument, margin); tui approve-with-changes (output byte-identity, `skip_reason` ordering, `start_failed` order); unix approve-with-changes (exit codes, stream split, helper purity). All accepted and folded in by hand.

Round 2: backend approve; lang:rust approve; unix approve; tui approve-with-changes (low).

Carried into implementation (low): build the old binary from `origin/main` in a separate worktree with its own `CARGO_TARGET_DIR`; `pass` still sets `report.skipped`; the test count may rise by exactly the characterisation tests added first (and they must pass on `origin/main`); the `head -c0` check proves something only if `print_stdout` surfaces EPIPE.
