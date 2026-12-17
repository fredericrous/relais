---
status: done
branch: prog/follow-ups/f183-total-stop-reports-suspend
repos: [relais]
ticket: relais:follow-ups/f183-total-stop-reports-suspend
---
# The `total` budget stop reports the suspended seconds

## Goal

Since #1071 a host sleep is charged to `total` only, so a `total` stop is where
a long suspend shows. A `work` stop's message names it; the `total` stop's does
not. Name it there too, with no change to which budget stops.

## Steps

1. `Limit::Total` becomes `Limit::Total { suspended_ms: u64 }`. Its stop
   message adds `(host suspended N min)` when `suspended_ms >=
   SUSPEND_THRESHOLD_MS`, and its evidence carries `suspended_ms`.
2. `end_on_exhausted` fills it from `budgets.suspended_ms()` (plus the
   inherited sleep of a `WorkBound::Own` bound).
3. Tests: a pure `decide` test for the message, and an engine test on a
   `SleepingClock` that a total stop after a suspend names the minutes.

## Code review

- relais: none — a one-field change to a stop message
