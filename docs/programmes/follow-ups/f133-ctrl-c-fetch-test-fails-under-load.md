+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# `a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock` fails under heavy load

## Question

Filed from f84's final answer (#959). `programme_cli::a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock` fails in the full `cargo test` run while the host is heavily loaded and passes when run alone; f84 does not touch `programme list` or signal handling. Is the test's timing (when the signal is sent, how long it waits for the child to exit) too tight for a loaded host, or does the fetch path leave a fetch or lock behind when the signal lands late? Compare f92 and f97, which hit the same class of failure.

## Look at

- `crates/relais/tests/programme_cli.rs`: the test and the wait it makes before and after the signal.
- `docs/programmes/follow-ups/f92-native-tests-fail-under-host-load.md`.

## Answer looks like

The test passes in a full run under load (a stress run of it, with the count named), by an event wait in place of a fixed delay; or a Resolution naming a real leak of a fetch or lock and its fix.

## Resolution

gist: the test's waits were failure bounds that a loaded host outran (5 s, 3 s); they are 60 s and 30 s, and no leak was found.

**A timing bound, not a leak.** The test already waited on events (the `sleep 60` child, the group emptying), but bounded them at 5 s and 3 s; a loaded host spawns `sh`, `git` and `sleep` slower than that. In `crates/relais/tests/it/programme_cli.rs` the fetch-start wait is now `LOAD_BOUND` (60 s) and the group-empty wait `EMPTY_BOUND` (30 s, below the child's `sleep 60` so a leaked child cannot pass by exiting). The `fetch` check joined the first poll (it raced the process snapshot), and a drop guard sends SIGKILL to the group so a failed run leaves nothing. The stop check stays a real assertion at 9 s (under the 10 s `FETCH_BACKSTOP`): relais dies of SIGINT itself in about 1.5 ms. The fetch and signal code are unchanged.

Measured: 20 of 20 passing, one after another, with 48 `yes` processes on 12 cores (load 105 at the start, 194 at the end); stop times 1.3 to 1.8 ms. Two local mutations, reverted: the stop bound set to 1 µs failed with the new message (elapsed, bound, rerun command); a leaked child that ignores SIGINT (`sh -c 'trap "" INT; sleep 45'` in the group) failed with `group not empty after 30.1s (bound 30s)`, and the drop guard then killed it. The plan's mutation "cancel path waits the 10 s backstop" was not run: relais has no SIGINT handler (the signal kills it by default, in about 1.5 ms), so no cancel path exists to slow down, and a local attempt to make it ignore SIGINT does not build (`libc` is a dev-dependency only). The 9 s stop check is therefore a cheap guard that has not been seen to fail on a real slow stop. The guard disarms once the group is empty, so it never signals a recycled pgid. Plan: `docs/plans/2026-12-14-ctrl-c-fetch-test-load.md`.
