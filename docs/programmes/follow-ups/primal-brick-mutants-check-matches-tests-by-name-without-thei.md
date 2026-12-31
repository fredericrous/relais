+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# mutants check matches tests by name without their package

## Question

`scripts/mutants_check.py` in greenlift matches affected tests by name without
their package. A test deleted in one package can therefore cover removed lines
in a test of the same name in another. Pass `(package, name)` pairs to
`lost_coverage` and add a two-package gate test. Both implementation reviewers
of [true-pirate](../fleet-orchestrator/true-pirate-the-sigint-listing-test-holds-when-it-stalls-pas.md)
(greenlift PR #1792) raised it; the gap was there before, and that change
extends it to `tests/*.rs`. Low.

## Look at

- `scripts/mutants_check.py` in greenlift: `lost_coverage` and the matching of
  affected tests by name.
- The two-package case: the same test name in two packages, one deleted.

## Answer looks like

`lost_coverage` takes `(package, name)` pairs, and a gate test fails when a
test deleted in one package is the only cover of removed lines in a same-named
test of another package. The CI mutation run still passes on main.
