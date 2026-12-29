+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# tests for the migrate set-aside paths

## Question

Filed by the fold of relais-modularise
[deep-prism](../relais-modularise/deep-prism-find-what-writes-greenlift-state-before-the-migr.md) from its leftovers (low).

deep-prism's review left these tests missing:

- the set-aside happening before the step is journalled, through `migrate`
  itself (not only the helper);
- the `--revert` hint being suppressed after a failed set-aside;
- a `Done` state-dir step beside a scratch-looking greenlift directory;
- a unit test for `Ledger::rows_beyond_schema` in `greenlift-ledger`.

## Look at

- `crates/greenlift/src/migrate/tests.rs`, `greenlift-ledger`.

## Answer looks like

- The four tests exist and pass; `make check` passes.
