---
status: done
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

| Check | Input -> expected | Observed |
| --- | --- | --- |
| `capacity_line_names_the_answer` | answer JSON -> `capacity ready=3 free=0 demand=1 cushion=1 launched=0 yielded=a,b` | passed |
| `a_live_pass_logs_its_capacity_answer_and_a_dry_run_does_not` | `start_ready` live -> `capacity ready=2 free=5 ... launched=2`; dry run -> no `pass.log` | passed |
| `a_failing_claim_still_logs_the_capacity_answer` | claim io error -> `Err`, line `launched=0` written first | passed |
| `a_record_without_claimed_at_still_parses` | old record JSON -> parses, `None` | passed |
| `pass_line` (notify) | `capacity ...` line -> no digest word | passed |
| `cargo test -p relais -- launch pass_line` | existing launch tests | 74 passed |

Clippy deferred to CI by the host-busy gate; rustfmt passed at commit.

## Non-goals

The 7-day rerun of the f70 measure waits for the data; the ticket's
Resolution names the format and records the follow-up rerun.

## Code review

Declared code review for relais: none — a small logging change.

## Decision log

- The plan panel (`plan-review`) was not run: a ticket agent under `claude -p` landed a small logging change; recorded here as accepted.
- `launched_at - claimed_at` is near zero by design (a driver claims right before it launches); the wait is the `ready>0 free=0` passes. Recorded in the ticket's Resolution and f126.

## Implementation review

- implementation-review round 1: approve-with-changes; 5 findings (Cell hidden write, placeholder test names, line lost on a failed launch, no live test, doc wording) all fixed.
- Delta 1: not resolved on the `&mut` out-parameter and a bool test helper; both fixed (value return, `PassMode`).
- Delta 2: approve-with-changes, every round-1 and delta-1 finding resolved; two low doc/test-name nits fixed. Drift advice (no feature delta) noted: `features/` not changed.
