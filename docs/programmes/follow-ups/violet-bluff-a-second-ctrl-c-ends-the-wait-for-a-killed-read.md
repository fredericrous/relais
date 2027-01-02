+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a_second_ctrl_c_ends_the_wait_for_a_killed_read_s_output fails on macos-15-intel

## Question
`a_second_ctrl_c_ends_the_wait_for_a_killed_read_s_output` failed on the
`test (macos-15-intel)` job at 89a07c990 (run 53115582122, `programme_drive.rs:4872`)
and passed on the same job in run 53117789855. Is the test timing-sensitive on the
macOS Intel runner (when the second signal lands relative to the killed read's
output), or does a real race hide behind it? Fix the test or the code it exercises,
whichever the cause shows.

## Look at
- The failing run's log: `gh run view 53115582122 --log-failed`, and the passing run `53117789855`.
- `programme_drive.rs` around line 4872, and the test that added it (pastel-bow, closed).
- Whether the test waits on a fixed delay or on an observable state.

## Answer looks like
The cause named, with a reproduction or a reason the failure cannot recur, and a PR
that makes the test deterministic. Filed from the fold of long-flame (#1897), which
reported it as a leftover; the macOS red itself was repaired by #1794.

It failed again on `test-macos-15-intel` in the post-merge tests of `main` at
2f39f4d (reported by secure-acorn, PR #1948; inbox line of 2027-01-02).

## Resolution
