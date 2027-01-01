+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# a killed load git's surviving output holder keeps greenlift waiting through Ctrl-C

## Question

From brisk-lens (greenlift PR #1850), not reproduced: after a load `git` is
killed, a surviving process that still holds its output pipe can keep greenlift
waiting up to 10 s (15 s when `git` was given input), and Ctrl-C does not end
that wait. Reproduce it with a fake `git` whose child keeps stdout open, then
make the output drain end on a second signal (or on the kill), and test it.

## Look at

- greenlift `crates/greenlift-core/src/procs.rs`: the output drain shared by
  every child process, and its 10 s / 15 s bounds.
- greenlift `crates/greenlift/tests/programme_drive.rs`: the three
  `a_second_ctrl_c_*` tests from brisk-lens.

## Answer looks like

A pseudo-terminal test in which a killed `git` leaves a child holding its
output, a second Ctrl-C ends greenlift promptly, and the test passes.

## Handoff

2027-01-01, held: relais run `run-663fa37607671-6a05` ended `budget_exhausted`.
Its `pre-commit-cargo-test` gate hit its 1800 s limit, then the run's work budget
ended the retry; the two partial logs hold no failed test. Its candidate is
committed on this branch, and the plan
`docs/plans/2027-01-01-second-signal-ends-output-drain.md` holds the focused
checks, all as expected.

The branch is rebased on ample-magnet, whose feature rule about this delay it
replaces, and the round 1 review findings are fixed.

Next, in order: a whole `pre-commit-cargo-test` pass on this tree (none has
finished yet); the push gates and `amont land`; the Resolution with
`status = "closed"`, `status: done` in the plan, and the merge. The code needs no
new worker run unless one of these finds something.
