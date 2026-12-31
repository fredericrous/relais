+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# primal-kelp review nits: MergeAfter wrap, Debug RunError, doc comments, empty ships test

## Question

Four review findings primal-kelp (greenlift PR #1721) left unfixed. Fix each, or record why it stays:

- A cut `merge-after:` lookup is wrapped as `ForgeError::MergeAfter`, so it prints as a failed lookup (`stranded/probe.rs`, `Listing::merged`). An interrupted lookup should read as interrupted.
- The new read path formats `RunError` with `Debug` rather than `Display` (`programme/reap.rs`).
- The doc comments on `ReadFailure::Failed` (`reap.rs`) and `run_prepared` (`procs.rs`) no longer list every cause or caller.
- The ship signal tests pass on an empty `ships` map, so "the ask stays recorded" is never asserted (`tests/programme_drive.rs`). Seed a recorded ask and assert it survives the signal.

## Look at

- crates/relais/src/cli/programme/stranded/probe.rs, programme/reap.rs, procs.rs, tests/programme_drive.rs; greenlift PR #1721

## Answer looks like

`make check` passes, and the ship signal test fails when the recorded ask is dropped.

## Resolution

gist: all four primal-kelp review findings are fixed; a cut `merge-after:` read is plain `interrupted`.

- `Listing::merged` returns `ForgeError::Interrupted` unwrapped. A cut pass
  prints no cause, so stderr is unchanged by this.
- `run_process` and `read_process` print `RunError` with `Display`.
- The doc comments on `ReadFailure::Failed`, `Runner` and `run_prepared` name
  their causes and callers.
- Each hung ship read signal test seeds an aged ask and asserts it survives.
  All three failed with the memo removed on an interrupt.

Plan: `docs/plans/2026-12-30-primal-kelp-review-nits.md`. The relais run
`run-663e040826786-e312` ended `budget_exhausted` while its check waited for a
host slot; its patch was applied by hand, verified with the focused tests and
reviewed.
