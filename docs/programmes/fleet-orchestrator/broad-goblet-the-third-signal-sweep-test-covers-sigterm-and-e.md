+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the third-signal sweep test covers SIGTERM and exit 143

## Question

`a_third_signal_during_the_lock_sweep_leaves_no_lock` (greenlift `crates/greenlift/tests/programme_stranded.rs`) sends only SIGINT through its seam `GREENLIFT_TEST_SIGNAL_IN_LOCK_SWEEP`, so nothing checks that a SIGTERM repeat during the sweep is deferred too and that the command then exits 143. Source: leftover of dusty-saddle (greenlift PR #1924).

## Look at
- greenlift `crates/greenlift/tests/programme_stranded.rs`: the third-signal test and its seam.
- `crates/greenlift/src/cli/programme/stranded/repository.rs`: `fetch_board` and the guard it holds through `clear_fetch_locks`.

## Answer looks like
The third-signal test runs for SIGINT and for SIGTERM: each leaves no lock the next fetch trips on, SIGINT exits 130 and SIGTERM exits 143. The SIGTERM case fails with the guard removed.
