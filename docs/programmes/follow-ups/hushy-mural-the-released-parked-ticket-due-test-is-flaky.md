+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The released parked ticket due test is flaky

## Question

`a_released_parked_ticket_starts_on_its_due_date_not_before` failed once on
ubuntu-latest and passed on a rerun of the same commit. After the early drive,
`released.t1` in the store was not an integer: the release was lost or not
yet written. The merge (#1365) changed no Rust. If the drive can lose a
release, this is a bug in relais and not only in the test.

It failed twice more on `main` on ubuntu-latest on 2026-12-25 (jobs
160251702210 and 160290130724), now at line 1632.

Again on 2026-12-26: job 160409081581, `programme_drive.rs:1636`.

Again on 2026-12-25 on PR #1415 (t68), job 160262730945 (run 51838210297,
attempt 1); the rerun was green.

Again on main's ubuntu CI after v0.126.2 (twice, 2026-12-26); the rerun was green.

Again on 2026-12-26 in run 51998076691 (dandy-coyote window, #1498), failing at `programme_drive.rs:1641`.

## Look at

- `crates/relais/tests/programme_drive.rs:1608`, the failing assertion.
- 1032370ca2, which made a released ticket wait for its due date.
- Run 51666672013, attempt 1, job `test (ubuntu-latest)`.

## Answer looks like

- The cause, shown by a run that fails every time under a forced ordering or
  load, or a written account of what was tried.
- A fix that removes the race. A longer timeout or a retry is not enough.
- 50 runs in a row pass under load.

## Resolution

gist: the drive dropped a release made in the second the held launch started; PR #1508 keeps it and 50 runs pass under load

The cause and the fix are in
[the release-second plan](../../plans/2026-12-26-release-second-keeps-release.md):
launches and releases are dated in whole seconds, so a release made in the
second the held launch started was dropped. [PR #1508](https://github.com/greenharness/greenlift/pull/1508)
keeps it (merged as 11aab830a4), and the plan records 50 passing runs under
load (35, then 15). `test (ubuntu-latest)` reads `success` on main after it.
Closed by the fold of upper-locket.
