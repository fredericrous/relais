+++
type = "task"
mode = "afk"
repairs_main = true
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# repair red main: test ubuntu-latest since 8d20b1c77

## Question

Main of relais has been red since 8d20b1c77. Red job: `test (ubuntu-latest)`.
Failing run: https://github.com/greenharness/greenlift/actions/runs/52904413270

## Look at
The failing `test (ubuntu-latest)` job log of the run above; the first failing test and the commit 8d20b1c77.

## Answer looks like
A merged PR that makes `test (ubuntu-latest)` pass on main again, with the cause named in the PR.

## Resolution

gist: a duplicate of acid-bugle: #1796 repaired it, and `test (ubuntu-latest)` is green on main at c9d2654dc.

1. **What failed.** `a_spent_run_restarts_on_its_branch_ahead_of_the_factory_and_is_judged_when_held_again`
   (`crates/greenlift/tests/programme_drive.rs:5951`), in 6 of the 7 main runs
   from faae2d771 to e2a87e3b4. 8d20b1c77 did not cause it: the test came with
   5c0ea9777, and faae2d771, before it, failed the same way.
2. **Why.** `World::wait_for_results` counted `.exit` files, which the launch
   creates empty before the session starts, so the next pass ran while the
   restarted t3 session was live and found the ticket held. Found here
   independently: with the fake session slowed by 8 s, the old wait failed 2
   of 2 runs at the line CI names, and a wait on the written status passed.
3. **Repair.** [acid-bugle](acid-bugle-repair-red-main-test-ubuntu-latest-since-12d3551.md)
   merged that same change first (#1796), so this ticket lands no code. Main's
   CI run 52916998814, on that merge, concluded `success`, with this test ok
   in `test (ubuntu-latest)`.
