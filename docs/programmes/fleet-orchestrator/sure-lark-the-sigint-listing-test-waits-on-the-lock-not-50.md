+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# the SIGINT listing test waits on the lock, not 500 ms

## Question

Filed from the fold of
[glad-cloud](glad-cloud-signal-stop-review-nits-repos-refresh-result-fet.md)
(greenlift PR #1719, 2026-12-30). The backend reviewer's low finding there
(rule `tests.holds-under-load`) was not fixed:
`a_list_that_cannot_be_written_is_still_said_under_sigint` in
`crates/greenlift/tests/programme_drive.rs` waits a fixed 500 ms for the
listing to reach its lock wait before it sends SIGINT. On a loaded host the
signal can land first, and the test fails although the code is right.

Make the test wait on something it can observe from the lock wait (a file,
a line, the lock holder's state) instead of a fixed sleep.

## Look at

- `a_list_that_cannot_be_written_is_still_said_under_sigint` in
  `crates/greenlift/tests/programme_drive.rs`, and how its sibling signal
  tests wait for their process to reach the point under test.

## Answer looks like

The test sends its signal only once the listing is seen waiting on the lock;
it passes 20 runs in a row with the host loaded (for example under a parallel
`cargo test` of the workspace).

## Resolution

gist: the listing says it waits for the list's lock, and the test signals only then.

A waiter on the lock left nothing to observe: no file, and an `flock` holder
cannot see who waits. So `Repos::update` now writes `greenlift: the list of
repositories is in use; waiting up to 2 s` to stderr once per wait, after
250 ms. The test waits for that line instead of sleeping 500 ms, and
asserts it appears once; a drive with the lock free does not print it.

Checks: with a 1 s delay forced before the listing's signal check, the old
test fails and the new one passes; without the line the new test fails; 20 of
20 runs passed with 12 CPU burners on 12 CPUs (load 44).

Not covered: a test that stalls for more than 1.7 s after seeing the line
would still signal a drive that gave up the wait. No test holds that a wait
shorter than 250 ms says nothing: a timed one would be flaky.
