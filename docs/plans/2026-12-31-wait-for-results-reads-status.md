---
status: active
branch: prog/follow-ups/acid-bugle-repair-red-main-test-ubuntu-latest-since-12d3551
repos: [relais]
adrs: []
ticket: relais:follow-ups/acid-bugle-repair-red-main-test-ubuntu-latest-since-12d3551
---
# Drive tests wait for a written exit status

## Goal

Get `test (ubuntu-latest)` on main back to green. It has failed on 4 of the
last 5 completed CI runs, always on one test:
`a_spent_run_restarts_on_its_branch_ahead_of_the_factory_and_is_judged_when_held_again`
(`crates/greenlift/tests/programme_drive.rs:5951`).

## Cause

`World::wait_for_results(n)` says it "waits until `count` launch results
exist and their sessions ended", but it counts `<launches>/*.exit` files.
The launcher creates every `.exit` file empty before the session starts
(`launch/claude_code.rs`, `spawn_detached`: "Created here, owner-only"). So
the helper returns once the 4th session has started, not once it has ended.
The drive reads a launch with no status as live (`record.rs`,
`read_exit(..).is_none()`). The test's next pass then finds t3's restarted
session still holding its claim, prints `skipped t3: … is held by <sid>
(0m old)`, and the `event held t3` assertion fails. On the loaded Ubuntu
runner the gap between the fake session writing its brief and its shell
writing the status is wide enough to lose this race most of the time.

## Change

1. `wait_for_results` counts only the `.exit` files that hold a parsed exit
   status, the same test `read_exit` makes. This matches its doc comment.
   Every caller waits for sessions that end; the two that start long
   sessions (`FAKE_TICKETS`) wait only after they have ended them.
2. Show the race first: a temporary `sleep` in the fake's t3 branch makes
   the test fail every time with the old helper and pass with the new one.
   The sleep is not committed.

No product code changes.

## Verification

- `cargo test -p greenlift --test programme_drive` passes, with the
  temporary delay and without it.
- `cargo clippy -p greenlift --tests` is clean.
- After the merge, the CI run on main reads `test (ubuntu-latest)`
  `conclusion: success`.

## Code review

lang:rust
