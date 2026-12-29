+++
type = "task"
mode = "afk"
status = "closed"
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

gist: a flake, not a regression; no code change; the ticket named the wrong test for the macOS leg.

decided-by: agent (ADR-0080)

Run 52025920290 (head 4a2679416) failed two different tests, one per leg,
not one test on both:

- `test (macos-15-intel)` failed `a_released_parked_ticket_starts_on_its_due_date_not_before`
  (`programme_drive.rs:1641` then, `store_of(..)["released"]["t1"].is_i64()`),
  75 passed and 1 failed.
- `test (ubuntu-latest)` failed `the_run_cap_line_is_said_once_per_event_a_day`
  (line 913 then, now 1059). Its log stamps the failure at 2026-12-27T00:00:09Z,
  seconds past UTC midnight. `cap_line_is_new` keys the line on
  `now / 86_400` (`drive/events.rs:151`), so a pass that straddles midnight
  UTC says the line again: the second drive sees a new day. This explains the
  Ubuntu leg; the macOS failure was at 23:44Z and has no such cause.

Neither reproduces. At current main the run-cap test passes alone and 12
copies in parallel under load, and a full `cargo test -p greenlift --test
programme_drive` passes. The CI runs after it fail on a different test each
time (`the_origins_line_names_both_groups…`, `a_probe_that_timed_out…`,
`a_missing_endpoint_is_not_found…`, windows legs), and `test (macos-15-intel)`
was green on 4 of the last 7 completed runs: slow shared runners, timing
assertions. No commit between 6d6249db2 and 4a2679416 touched the run-cap
line or its day key. Main is not red from this test, so no repair is made.

leftovers: file one `afk` ticket to make `the_run_cap_line_is_said_once_per_event_a_day`
independent of the wall clock (a fixed `now` or a midnight-safe retry), and the
same check for `a_released_parked_ticket_starts_on_its_due_date_not_before`.
