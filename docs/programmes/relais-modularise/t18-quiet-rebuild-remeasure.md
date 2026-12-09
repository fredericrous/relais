+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
due = "2026-12-02"
repos = ["relais"]
+++
# Re-measure the one-line-edit rebuild on a quiet host after the core and policy cuts

## Question

t08 measured the rebuild after a one-line edit at 20.9 to 25.7 s with other sessions holding slots (load 5 to 7), against a 19 s quiet baseline and a 10 s target. Take it again with `greengate slots` showing no holder: median of 3 samples each for `verify/mod.rs`, `runner/mod.rs` and `greenlift-core/src/ids.rs`. t09 (the `greenlift-policy` cut) measured again on a saturated host (3 of 3 slots, load 11 to 13): `verify/mod.rs` 41.3 s and `runner/mod.rs` 29.3 s medians, with greenlift-policy never rebuilt. Measure the tree after t09, and add `greenlift-policy/src/outcome.rs` as a fourth file. A median above 21 s is a regression to record here; the structural cut stays either way (it is the base of t09 to t17), and the 10 s target passes to t16.

## Look at

- t08's Resolution (`t08-crate-core.md`) for the figures and the method.
- `t01-coupling-map.md` for the baseline method (`cargo build -p relais --tests`, a comment appended).

## Answer looks like

The three medians, the load and `greengate slots` output at the time, and one line: within the 19 s baseline, between 19 and 21 s, or a regression.

## Resolution

Measured 2026-12-06 at origin/main fb7cf9d0f (after t17), in a fresh worktree warmed by one full `cargo build -p relais --tests` (2 m 00 s). Method: t01's, a comment line appended, `cargo build -p relais --tests`, three samples per file, the file restored between files.

`greengate slots` showed `0 of 3 held` before every sample (waiting: 0). The load average was 5.7 to 7.8 (one minute) throughout, from unqueued processes outside the slot queue (node, rg, other sessions' editors), so the host was slot-quiet, not CPU-idle. The host was first waited on until no slot was held and the load fell below 3; it then drifted back to about 6.

| File | Samples (s) | Median |
| --- | --- | --- |
| `greenlift-verify/src/repo.rs` (stands in for `verify/mod.rs`, which t16 moved out) | 11.6, 10.9, 11.4 | 11.4 s |
| `relais/src/runner/mod.rs` | 11.3, 10.2, 9.5 | 10.2 s |
| `greenlift-core/src/ids.rs` | 17.5, 16.8, 17.9 | 17.5 s |
| `greenlift-policy/src/outcome.rs` | 17.1, 16.9, 16.3 | 16.9 s |

Result: within the 19 s baseline for every file; no regression. The 10 s target is not met for `verify` (11.4 s) and sits at it for `runner` (10.2 s); `greenlift-core` and `greenlift-policy` edits rebuild their dependents and cost 17 s. The 10 s target stays with t16 (done) and its follow-ups.
