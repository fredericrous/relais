+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Add reasons to the herdr let _ = discards

## Question

The ten pre-existing `let _ =` discards in `herdr/pending.rs` and `herdr/sweep.rs` carry no same-line reason, which rule `errors.never-swallowed` requires. The implementation review of t35 raised them; they moved unchanged. Add a same-line reason to each, with no behaviour change.

## Look at

- `crates/greenlift-programme/src/programme/herdr/pending.rs` and `herdr/sweep.rs`: the `let _ =` lines.
- The rule `errors.never-swallowed` (`greentopo rule errors.never-swallowed`).

## Answer looks like

Every `let _ =` in those two files has a same-line comment giving the reason the result is ignored. `cargo test -p greenlift-programme` passes and `cargo clippy -p greenlift-programme --all-targets -D warnings` exits 0.
