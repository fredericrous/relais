+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# programme_watch tests collide under nextest

## Question

On 2026-12-23 a throwaway CI workflow timed `cargo test` against
`cargo nextest run` on `ubuntu-latest`, one warm build, each runner twice,
under `tini -s` (run 51360145937, branch `chore/faster-rust-loop-2`).
Timings: `cargo test` 345 s and 339 s, nextest 313 s and 313 s, about 8 %
faster.

nextest's second run failed two tests that passed in its first run and in
both `cargo test` runs, each in 0.028 s:

- `relais::programme_watch all_lists_every_programme_with_its_slug_and_takes_no_slug`
- `relais::programme_watch an_attached_root_session_is_left_alone_and_listed`

nextest runs every test in its own process, in parallel across binaries, so
a test that shares a fixed path, port, environment variable or state
directory with another test can collide there and not under `cargo test`'s
one-process-per-binary threads. Why do these two fail under nextest?

## Look at

- `crates/relais/tests/programme_watch.rs`: the two tests and their fixtures
  (temporary directories, `HOME` or `XDG_*` overrides, sockets, lock files).
- Run them under nextest in a loop: `cargo nextest run -p relais --test programme_watch --retries 0` about 20 times, and with the whole suite, to see whether they fail alone or only beside other binaries.

## Answer looks like

The shared resource named, and either a fix that makes both tests pass 20
nextest runs in a row, or a reason they cannot run under nextest. Whether
CI's test step should then move to nextest is a separate decision: the gain
measured is about 30 s on a 5.5 min suite.

## Resolution

gist: the tests shared the host's process table: each one's `pgrep -f` probe used the same pattern and found another's; the pattern and the session ids now hold the pid.

- **The shared resource.** `pgrep_works()` asked once per process whether
  `pgrep -f -- no-process-has-this-9f8e7d` exits 1. Its `OnceLock` kept the
  threads of `cargo test` apart, but nextest runs one process per test, so two
  probes alive together match each other's arguments and exit 0. With `CI` set
  that fails the test; without it the test was skipped and read as passed.
- **Not only these two tests.** Any test that asks the probe can lose. On a
  Mac with `CI=1`, 20 of 29 failed in one nextest run, all with the probe's
  message. The CI log kept no message for its two failures; that they are this
  one rests on their 0.028 s, too short for the fixture, and on the local runs.
- **The same table, a second way.** The session ids that `programme watch`
  looks for with `pgrep` were fixed too. Two runs of the file at once on one
  host failed 6 times out of 6, each reading the other's sessions as live.
- **The fix.** The probe's pattern is `no-process-has-this-9f8e7d-<pid>-end`,
  held by `a_probe_does_not_match_another_test_process`, and every session id
  holds the pid. 20 nextest runs in a row, 20 `cargo test` runs in a row, 10
  pairs of nextest runs at once and the whole suite once under nextest (4926
  tests) pass.
- **No silent skip.** The file's tests now fail, with or without `CI`, when
  `pgrep` or perl does not work, instead of returning early and passing. That
  early return had hidden the collision outside CI.
- **CI's runner** is unchanged; moving it to nextest is a separate decision.

Plan: `docs/plans/2026-12-25-pgrep-probe-pattern-per-process.md`.
