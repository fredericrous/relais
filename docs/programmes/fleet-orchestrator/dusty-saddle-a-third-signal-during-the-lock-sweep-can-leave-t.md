+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a third signal during the lock sweep can leave the lock

## Question


A third signal during the board-fetch lock sweep ends the process and can leave the lock behind. The sweep should say on stderr that it is running, and `--quiet` must not hide its warnings. Source: leftover of spicy-jar (greenlift PR #1887).

## Look at
- greenlift `crates/greenlift/src/cli/programme/stranded/repository.rs`: the sweep and its signal handling.
- The `--quiet` handling of the stranded output.

## Answer looks like
A test shows that a third signal during the sweep leaves no lock the next fetch trips on. The sweep prints its running line, and a warning still prints under `--quiet`, each with a test.

## Resolution

gist: the board fetch holds a read guard across its lock sweep, so a repeated signal there is only recorded and no lock stays; the sweep's line and warnings print under `--quiet`.

`fetch_board` (`crates/greenlift/src/cli/programme/stranded/repository.rs`)
takes `interrupt::reading()` before the fetch and drops it right after
`clear_fetch_locks`, before anything else is written. The sweep's running line
(`<name>: clearing the stopped fetch's ref locks`, plus `; a repeated signal
waits` when a signal stopped the fetch) is written from a helper thread joined after the guard drops, so a
blocked stderr never keeps repeats deferred. The warnings and a hint
(`if the next fetch fails with "cannot lock ref", remove the .lock file it
names …`) print whatever `--quiet` says. The search deadline is now checked
before each directory too. Tests in `crates/greenlift/tests/programme_stranded.rs`:
`a_third_signal_during_the_lock_sweep_leaves_no_lock` (a test seam,
`GREENLIFT_TEST_SIGNAL_IN_LOCK_SWEEP`, sends the third SIGINT inside the sweep;
red with the guard removed, the process dies by the signal) and
`a_lock_that_stays_is_said_under_quiet`. Plan:
`docs/plans/2027-01-01-lock-sweep-survives-third-signal.md`.
