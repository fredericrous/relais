+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repairs_main = true
repos = ["relais"]
+++
# repair red main: test (ubuntu-latest) since 12d355195f

## Question

Main CI is red on repository relais (remote greenharness/greenlift) since
12d355195f. Red job: `test (ubuntu-latest)`. Failing run:
https://github.com/greenharness/greenlift/actions/runs/52890481938 (sha 12d355195f).
Find why the job fails on Ubuntu and repair it so main goes green.

## Look at

- `gh run view 52890481938 --log-failed` for the failing step of `test (ubuntu-latest)`.
- The changes merged at 12d355195f and after, for Linux-specific behaviour or flaky tests.

## Answer looks like

A merged PR after which `test (ubuntu-latest)` on main reads `conclusion: success`
explicitly, or a ticket naming the cause if it cannot be fixed here.

## Resolution

gist: the drive tests' `wait_for_results` counted `.exit` files the launcher creates empty, so a pass could run while t3's restarted session was live; it now waits for a written status.

The red job failed on one test,
`a_spent_run_restarts_on_its_branch_ahead_of_the_factory_and_is_judged_when_held_again`
(`crates/greenlift/tests/programme_drive.rs:5951`), on 4 of the 5 completed
main runs before this fix. It had also failed before 12d355195f (faae2d771e).
The merge at 12d355195f changed only docs. The cause was a race in the test
helper, not in the drive. `World::wait_for_results` counted
`<launches>/*.exit` files, and `spawn_detached` creates each one empty
before the session starts. The helper therefore returned while the restarted
t3 session was still running. The drive's next pass saw t3's claim as live
(`skipped t3: … is held by <sid>`) and never judged the hold.

The helper now counts only exit files that hold a status, using
`record::read_exit`, and its timeout names the counts and the directory.
Red loop: a temporary `sleep 2` in the fake's restarted t3 session fails the
old helper at `:5951` with CI's exact output, and the new helper passes.
Without the delay, `cargo test -p greenlift --test programme_drive` passes
all 126 tests. Plan: `docs/plans/2026-12-31-wait-for-results-reads-status.md`.
