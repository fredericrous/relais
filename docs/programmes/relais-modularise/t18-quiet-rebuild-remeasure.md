+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
due = "2026-12-02"
repos = ["relais"]
+++
# Re-measure the one-line-edit rebuild on a quiet host after the core cut

## Question

t08 measured the rebuild after a one-line edit at 20.9 to 25.7 s with other sessions holding slots (load 5 to 7), against a 19 s quiet baseline and a 10 s target. Take it again with `greengate slots` showing no holder: median of 3 samples each for `verify/mod.rs`, `runner/mod.rs` and `greenlift-core/src/ids.rs`. A median above 21 s is a regression to record here; the structural cut stays either way (it is the base of t09 to t17), and the 10 s target passes to t16.

## Look at

- t08's Resolution (`t08-crate-core.md`) for the figures and the method.
- `t01-coupling-map.md` for the baseline method (`cargo build -p relais --tests`, a comment appended).

## Answer looks like

The three medians, the load and `greengate slots` output at the time, and one line: within the 19 s baseline, between 19 and 21 s, or a regression.

## Resolution
