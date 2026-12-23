+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Add a header to each split child file

## Question

The 22 child files created by the t35 split of `greenlift-programme` have no `//!` module header. The rust review raised it at low severity. Add a short `//!` header to each child file stating what the module holds, with no behaviour change.

## Look at

- The 22 new child files under `crates/greenlift-programme/src/programme/` (the `load/`, `herdr/`, `budget/`, `drive/`, `parse/`, `graph/`, `claim/store/`, `reclaim/`, `reap/` and `map_merge/` directories), as listed in t35's Resolution.

## Answer looks like

Each of the 22 child files opens with a `//!` header of one or two lines. `cargo test -p greenlift-programme` passes and `cargo fmt --check` exits 0.
