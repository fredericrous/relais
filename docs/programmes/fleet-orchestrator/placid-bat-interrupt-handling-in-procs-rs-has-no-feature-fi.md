+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# interrupt handling in procs.rs has no feature file

## Question

The review of greenlift PR #1752 (unbent-cradle) advised a feature file for the
interrupt handling in `procs.rs`, and no feature owns that path. Write one: the
first signal, a second signal with a git read alive (the read's grace is cut
short and its group is killed), and a second signal with no read alive (the
process ends by the signal). Link it so the feature-map test covers it.

## Look at

- greenlift `crates/greenlift-core/src/procs.rs`: `interrupt::defer`, the
  signal counts, the `reading()` guard and `second_asked()`.
- greenlift `features/` for the file layout and its Rules style.
- The feature-map test in `crates/greenlift/tests/it/feature_map.rs`.

## Answer looks like

The feature file states the three cases with the behaviour each one keeps, and
the feature-map test passes with it. `make check` passes.
