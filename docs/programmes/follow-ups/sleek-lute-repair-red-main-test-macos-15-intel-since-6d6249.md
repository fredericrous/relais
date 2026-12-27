+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main: test (macos-15-intel) since 6d6249db2

## Question

Main has been red since 6d6249db2726146e294ccb316ac446912492c620 (merge of
PR #1504). The red job is `test (macos-15-intel)`. Failing run:
https://github.com/greenharness/greenlift/actions/runs/52025920290 (CI,
conclusion failure, head 4a2679416). In that run the failing test is
`the_run_cap_line_is_said_once_per_event_a_day`
(`crates/greenlift/tests/programme_drive.rs:913`), 75 passed and 1 failed.

The same run also failed `test (ubuntu-latest)`
(job https://github.com/greenharness/greenlift/actions/runs/52025920290/job/160860942950),
which the event did not name; its failing test was not read here. Run
52025883638 at 6d6249db2 itself was skipped, not failed.

Why does `the_run_cap_line_is_said_once_per_event_a_day` fail on macOS
(and on Ubuntu), and what repair makes main green?

## Look at

- `crates/greenlift/tests/programme_drive.rs` around line 913, and the run-cap
  line it asserts on.
- The log of the failing run: `gh run view 52025920290 --repo greenharness/greenlift --log-failed`
  (job 160860943018 for macOS, 160860942950 for Ubuntu).
- The commits between 6d6249db2 and 4a2679416 that touch the run-cap line or
  the day/event keying it depends on.

## Answer looks like

A fix that makes `the_run_cap_line_is_said_once_per_event_a_day` pass on
`test (macos-15-intel)` and `test (ubuntu-latest)`, with the cause named, and a
regression test if the cause was a missing case; or a Resolution showing the
test is a flake and why it failed on both legs.

## Resolution
