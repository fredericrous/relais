+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Group the imports in `write_lease.rs` like its sibling child modules

## Question

Filed from t30's review (PR #905). The low finding that stayed open: the import block in
`crates/greenlift-admission/src/admission/write_lease.rs` was left as it was when the
`WriteLeases` map moved into that file. Does it match the grouping its sibling child modules
use?

## Look at

- `crates/greenlift-admission/src/admission/write_lease.rs`: the import block.
- The import blocks of `lifecycle.rs`, `decision.rs` and `training.rs`, which t30 touched.

## Answer looks like

The imports in `write_lease.rs` grouped the way the other child modules are, with no behaviour
change and the test count still 171. The `.0` access on `TrainingStarts` and `WriteLeases` is
not part of this story: t30 recorded it as deliberate.
