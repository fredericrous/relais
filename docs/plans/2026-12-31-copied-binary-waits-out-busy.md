---
status: active
branch: prog/follow-ups/hearty-pebble-repair-red-main-test-ubuntu-latest-since-0c5fa79
repos: [relais]
ticket: relais:follow-ups/hearty-pebble-repair-red-main-test-ubuntu-latest-since-0c5fa79
plan-id: p-01MB4V0B54F9WFH2TF0W0STKKM
---
# A copied binary waits out "Text file busy" before its first run

## Review panel

👉 **Decide:** none; a ticket agent runs it (programme approval).
📍 relais · 1 phase · 620 words · next: Phase 1. Panel: backend, lang:rust, tui, unix.
**Changed by review:** the test drives `copy_executable` and asserts before the join; stdin null; a 200-run loop.
**Verdicts:** 4 approve; codex (high) 1 carried; words 470 → 620 (×1.32, a fix to a test that could not go red).

## Picture

```
test A: fs::copy(BIN, "with space/greenlift") test B (same process):
        open(dst, write) ........ close         fork() -> child holds dst's
                                                write fd until it execs
        exec(dst) -> ETXTBSY  <-- today, red    (twenty_parallel_claims)

after:  copy_executable(BIN, dst)
        = copy + run `dst --version`, retried while ETXTBSY (<= 10 s)
        then exec(dst) as before -> never busy again
```

The copy's write handle leaks into a sibling test's fork; the helper waits
until that fork has exec'd before the test runs the copy.

## Goal

`main` has been red on `test (ubuntu-latest)` since 0c5fa79b7: CI run
52792837791 (on e8162d49f) failed in
`programme_merge_install::an_install_path_with_a_space_is_quoted_and_a_second_run_is_idempotent`
at line 199 with `ExecutableFileBusy` ("Text file busy"). The failure needs
load. The test copies the `greenlift` binary into a spaced directory and
runs it at once, while a sibling test in the same binary
(`twenty_parallel_claims_exit_zero_and_write_one_value`) forks twenty
children. A fork made while the copy's write handle is open keeps that handle
until it execs, and Linux refuses to exec a file open for writing. The runs
after it (52795383491, 52798275351) were green: it is a flake, not a steady
failure. `programme_merge_map.rs::spaced_binary` has the same copy-then-exec
race, with git as the exec'ing process.

## Non-goals

- No change to the shipped binary: the race is in the tests' own copy.
- No serialising of the forking tests: the wait costs nothing on a green run.

## Code review

- relais: backend, lang:rust, unix (tui, architect left out: test-only, no output or contract change)

## Behaviour

- `crates/greenlift-core/src/test_support.rs`: the busy-retrying exec of
  `prime_script` moves into a private `#[cfg(unix)] run_once_waiting_out_busy(path, arg)`;
  `prime_script` calls it with `prime`. A new
  `#[cfg(unix)] pub fn copy_executable(from, to)` copies, then runs
  `to --version` through it. Stdin is null, output is discarded and the exit
  code ignored, as for `prime_script`; a non-busy exec error panics with the path. Both panic messages (the non-busy error and "still busy" after 10 s) name the path, the argument actually run (`prime` or `--version`) and the error, not a fixed `prime`.
- Added at implementation review (`reliability.every-wait-is-bounded`): the
  run is spawned and its wait bounded by `RUN_DEADLINE`, 300 s (macOS's
  first-exec check measured 15–27 s under load), then the child is killed,
  reaped and the test fails; a unix test covers that branch.
- The two `std::fs::copy(BIN, …)` in the merge-driver tests become
  `copy_executable(BIN, …)`.
- Regression check, `#[cfg(target_os = "linux")]` in test_support's tests:
  create an empty destination named `true` in a scratch directory, open a
  write handle on it in the test thread and move that handle into a thread
  (the forked child's stand-in) that drops it 200 ms after the copy has
  landed (the destination's length equals `/bin/true`'s), call
  `copy_executable("/bin/true", dst)`, then assert one plain exec of the
  copy, with no retry, succeeds, before the closer thread is joined. A copy
  that only copies then meets the open handle and fails. A test thread held
  off the CPU for 200 ms between the copy and that exec passes without the
  retry: a missed catch on one unlucky run, never a false failure.

## Phases

- [x] Phase 1: the helper and its Linux regression test in
  `crates/greenlift-core/src/test_support.rs`; its use in
  `crates/greenlift/tests/programme_merge_install.rs` and
  `crates/greenlift/tests/programme_merge_map.rs`; the ticket's Resolution in
  `docs/programmes/follow-ups/hearty-pebble-repair-red-main-test-ubuntu-latest-since-0c5fa79.md`.

## Verification

- Red first: with `copy_executable` reduced to the copy, the regression test fails
  with `ExecutableFileBusy` in a Linux container (podman, `rust` image; the
  workstation is macOS, where exec does not refuse); green with the helper.
- `cargo test -p greenlift --test programme_merge_install --test
  programme_merge_map` and `cargo test -p greenlift-core test_support`
  green locally; the repository's lint and test gates at push.
- In the Linux container, the `programme_merge_install` test binary run 200
  times under CPU load, before and after: record the `ExecutableFileBusy`
  count of each; expected 0 after. A "before" count of 0 is recorded as not
  reproduced, and the regression test is then the proof.
- After merge, `test (ubuntu-latest)` green on the merge's CI run on `main`.

## Results

Linux: podman, `rust` image, kernel 6.17.7, as root; six busy loops for load.

- Red first: with `copy_executable` reduced to the copy, the regression test
  failed with `ExecutableFileBusy` (test_support.rs, the plain exec); with the
  wait, it passes.
- 200 loaded runs of the `programme_merge_install` test binary: 3 failed with
  "Text file busy" before, 0 after.
- `programme_merge_install`: 9 of 9 pass on Linux. `programme_merge_map`: the
  same 4 tests fail on this branch and on `origin/main` in the container
  (the driver exits 70 there, root in a container); the two tests that use
  the copied binary pass. CI's ubuntu job passes all nine.
- macOS: both suites and the core tests pass; clippy `-D warnings` and fmt
  clean.

## Full reviews (reference)

- Round 1 (sonnet): backend approve-with-changes (42k, 52 s): test through
  `copy_executable`; a 200-run loop before and after; `unix` profile. lang:rust
  approve-with-changes (37k, 61 s): same test point; private helper
  `cfg(unix)`. unix approve-with-changes (25k, 34 s): handle opened in the
  test thread; stdin null. tui approve-with-changes (20k, 19 s): panic
  messages name the argument. All accepted.
- Round 2 (resumed): backend, lang:rust, unix, tui approve; no findings.
- Codex (high effort): approve-with-changes. [high] the closer was joined
  before the plain exec, so a copy-only helper still passed: accepted
  (closer drops 200 ms after the copy lands; assert before the join). [medium]
  run both integration suites on Linux before the push: carried into
  implementation. Re-run of all four seats on that edit: approve.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=050b40504241 -->
