+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

No: `write_lease.rs` had its `std` imports split across two groups, with a blank line between
`use std::time::Instant;` and `use std::collections::BTreeMap;`. The siblings (`lifecycle.rs`,
`decision.rs`, `training.rs`) keep one `std` group, sorted, then a blank line, then `use super::…`.
Fixed: `write_lease.rs` now has one sorted `std` group matching them. The `.0` access is untouched.
Tests: `greenlift-admission` reports 170 passed, 1 ignored, the same on `origin/main` and on this
branch; `cargo fmt --all -- --check` exits 0. Plan: `docs/plans/2026-12-12-write-lease-import-grouping.md`
(its `ticket:` names this ticket as f103; renumbered f110, then f121, in the f70 fold).

gist: `write_lease.rs` std imports grouped like the sibling child modules; no behaviour change.
