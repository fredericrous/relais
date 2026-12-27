+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# shared_state tick.rs and fake.rs get an owning feature file

## Question

The implementation reviews of PR #1543 (greenharness/greenlift) report
`crates/greenlift/src/shared_state/tick.rs` and `fake.rs` as unmapped: no
feature file owns them. Give them an owning feature file, so the feature map
reports them as covered.

## Look at

- `crates/greenlift/src/shared_state/tick.rs` and `fake.rs` in greenlift.
- The existing feature files in `features/` in greenlift, and the feature map's
  rule for an owner.

## Answer looks like

Both files have one owning feature file that names them, and the feature map
reports no unmapped file under `shared_state`.
