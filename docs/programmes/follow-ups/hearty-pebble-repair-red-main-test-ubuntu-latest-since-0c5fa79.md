+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main: test ubuntu-latest since 0c5fa79b7

## Question

`main` has been red since 0c5fa79b7 on the `test (ubuntu-latest)` job.

- Since sha: 0c5fa79b7 (merge of #1730)
- Red job: `test (ubuntu-latest)`
- Failing run: https://github.com/greenharness/greenlift/actions/runs/52792837791
  (CI on e8162d49f, the merge after 0c5fa79b7; its `test (ubuntu-latest)` job is `failure`)

Find the failing test or step in that job's log, decide whether it fails every
time or only under load, and repair it with a regression check that goes red
first. Confirm that the same job passes on a later main run.

## Look at

- The failing `test (ubuntu-latest)` job of run 52792837791, and its log.
- The run for 0c5fa79b7 itself (run 52792733656 is `skipped`, run 52789722817
  is `success`), to see whether the job was already flaky before e8162d49f.
- The runs after e8162d49f (52795383491, 52798275351) to see whether the
  ubuntu job still fails on main.

## Answer looks like

- `test (ubuntu-latest)` passes on repeated runs of main, and `main` is green.
- The repair has a regression check that failed before the fix.

## Resolution

gist: the ubuntu flake was "Text file busy" on a freshly copied greenlift binary; `copy_executable` now waits it out, red-first test included.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/hearty-pebble-repair-red-main-test-ubuntu-latest-since-0c5fa79.md

Plan: `docs/plans/2026-12-31-copied-binary-waits-out-busy.md`.

1. **What failed.** Run 52792837791 (e8162d49f): `programme_merge_install::an_install_path_with_a_space_is_quoted_and_a_second_run_is_idempotent`
   panicked at line 199 with `ExecutableFileBusy`. The test copies the binary
   and runs it at once, while `twenty_parallel_claims_exit_zero_and_write_one_value`
   in the same test binary forks twenty children. A fork made while the
   copy's write handle is open keeps it until it execs, and Linux refuses to
   exec a file open for writing.
2. **Every time or under load.** Under load only: the runs after it
   (52795383491, 52798275351) were green, and in a Linux container with six
   busy loops, 3 of 200 runs of the unfixed test binary failed this way.
   `programme_merge_map::spaced_binary` had the same race.
3. **Repair.** `test_support::copy_executable` copies, then runs the copy once
   with `--version`, retrying while busy (up to 10 s), the wait
   `prime_script` already did. Both copy sites use it. After it: 0 of 200
   loaded runs failed.
4. **Regression check.** `a_copy_still_open_for_writing_elsewhere_runs_once_the_handle_closes`
   (Linux only) holds a write handle on the destination until 200 ms after
   the copy lands. With `copy_executable` reduced to the copy, it failed with
   `ExecutableFileBusy`; with the wait, it passes.
