+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# `runner::tests::native` fails once under heavy host load

## Question

Filed from the relais inbox: an entry of 2026-12-01 (session 73cfad9a) records one earlier failure of
`a_failure_before_the_publication_leaves_no_selectable_candidate_on_either_path` under load ~40–60. A second
one came on t21's first land attempt (2026-12-10): 2 of 1461 tests failed in `runner::tests::native`, among
them that test, which failed with `sending on a closed channel` instead of the full-disk `Blocked`. The host
ran at load ~40–63. The same tests passed alone and in three full runs of their module (43/43 each). Should
they tolerate host load, so a loaded host does not fail a land?

## Look at

- `crates/relais/src/runner/tests/native.rs`, `a_failure_before_the_publication_leaves_no_selectable_candidate_on_either_path` (line 2530) and the fixed time limits in the module.
- `docs/programmes/relais-modularise/map.md`, Handoff Lessons: "a slot-quiet host is not a quiet host".

## Answer looks like

Each time-limited test in `runner::tests::native` either waits on an event rather than a fixed
time, or its limit scales with the measured load, and it passes at load 60 in a repeated run.
Or a Resolution says why the limit stays fixed and what settles it.
