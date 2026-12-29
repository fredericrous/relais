+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Make the run-cap line test independent of the wall clock

## Question

Two tests in `crates/greenlift/tests/programme_drive.rs` read the wall clock,
and CI has failed them: `the_run_cap_line_is_said_once_per_event_a_day` on
`test (ubuntu-latest)` of run 52025920290, stamped 2026-12-27T00:00:09Z, seconds
past UTC midnight (`cap_line_is_new` keys the once-a-day line on
`now / 86_400`, `crates/greenlift/src/cli/programme/drive/events.rs:150`), and
`a_released_parked_ticket_starts_on_its_due_date_not_before` on
`test (macos-15-intel)` of the same run, failed at 23:44Z, where midnight does
not explain it. Make both independent of the wall clock: inject a fixed `now`
into the day-keyed check, or retry across the day boundary. Decide which, and
say why the macOS failure is or is not the same cause.

## Look at

- `crates/greenlift/src/cli/programme/drive/events.rs:150` (`cap_line_is_new`)
  and its call sites (`events.rs:230`, `owner.rs:138`).
- `crates/greenlift/tests/programme_drive.rs`: the run-cap test (around line
  1059) and `a_released_parked_ticket_starts_on_its_due_date_not_before` (around
  line 1641).
- The failing logs: `gh run view 52025920290 --repo greenharness/greenlift --log-failed`.

## Answer looks like

Both tests pass with the wall clock fixed or moved across midnight, with the
cause of each named in the PR. The day-keyed check takes its `now` from the
caller in tests, or the test retries across the day boundary.

