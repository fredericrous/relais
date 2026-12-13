---
status: active
plan-id: f109-pass-log-capacity-answers
branch: prog/follow-ups/f109-pass-log-records-capacity-answers
repos: [relais]
ticket: relais:follow-ups/f109-pass-log-records-capacity-answers
---
# Record each drive pass's capacity answer

## Goal

Make the f70 ticket-wait measure computable: each drive pass records what
`programme capacity` answered, and each launch record carries the claim time.

## Phases

1. `pass.log` gets one line per pass that asked for capacity:
   `capacity ready=R free=F demand=D cushion=C launched=L` (+ ` yielded=<slugs>`),
   written after the launches of `start_ready` (not on a dry run).
2. `LaunchRecord` gets `claimed_at: Option<i64>` (serde default, skipped when
   none), read from the driver's claim by `drivers_claim` in `programme launch`.
3. Tests: `capacity_line`, the old-record parse, the digest ignoring the new word.
4. Wants history is NOT kept: the `capacity` lines carry demand and cushion
   per pass, so the one-file-per-map wants record stays as it is.

## Verification

- `cargo test -p relais` for the new tests and the drive/launch modules.
- A real `relais programme drive --dry-run` writes no line; a live pass is
  covered by the unit test of the line format.

## Non-goals

The 7-day rerun of the f70 measure waits for the data; the ticket's
Resolution names the format and records the follow-up rerun.

## Code review

Declared code review for relais: none — a small logging change.
