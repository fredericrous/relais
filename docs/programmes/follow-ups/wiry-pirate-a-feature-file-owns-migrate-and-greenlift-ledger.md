+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a feature file owns migrate and greenlift-ledger

## Question

Filed by the fold of relais-modularise
[deep-prism](../relais-modularise/deep-prism-find-what-writes-greenlift-state-before-the-migr.md) from its leftovers (low).

No feature file owns `crates/greenlift/src/migrate` or the
`greenlift-ledger` crate. Add or extend the feature file(s) that should own
them, as the repository's other feature files do.

## Look at

- The repository's feature files and the check that reads them.

## Answer looks like

- Both paths have an owning feature file; the owners check and `make check`
  pass.
