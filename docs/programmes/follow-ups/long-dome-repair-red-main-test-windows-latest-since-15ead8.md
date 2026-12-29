+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# Repair red main: test (windows-latest) since 15ead87d8

## Question

Main has been red since 15ead87d81 (merge of PR #1491). The red job is
`test (windows-latest)`. Failing run:
https://github.com/greenharness/greenlift/actions/runs/51998076691 (CI,
conclusion `failure`). The same run also shows `test (ubuntu-latest)` as a
failure. The windows job is the one this ticket owns. Why does
`test (windows-latest)` fail at that commit, and what turns main green?

## Look at

- `gh run view 51998076691 --repo greenharness/greenlift --log-failed` for the
  `test (windows-latest)` job: the test name, the assertion or panic, and the
  file and line.
- The diff of 15ead87d8 (PR #1491) against its parent, for what first reached
  the Windows test.
- Whether `test (ubuntu-latest)` in the same run is a separate failure. If it
  is, file its own ticket and do not fold it in here.

## Answer looks like

A PR that makes `test (windows-latest)` pass on main, with the cause named from
the failed-job log. The job `conclusion` is read from the run, not from
`--exit-status`. If the job is a flake, its own ticket is filed.

## Resolution

gist: the `fleet_claim` failure was fixed by PR #1498; the Windows job's current red (origins-line test, since 512088582) is fixed by building the expected path with `join`.

Cause at 15ead87d81, from the failed-job log of run 51998076691:
`a_shared_state_with_no_shared_key_is_refused_with_the_next_command`
(`crates/greenlift/tests/fleet_claim.rs:339`) expected an unquoted path in
the `next:` line. PR #1498 fixed it, and main was green again through
fb3d0036e.

The job is red again since 512088582 (PR #1614), from the logs of the runs on
512088582, 945ca5ab5, 12f40003a and a2bf0791b:
`the_origins_line_names_both_groups_capped_and_reads_a_timed_out_one`
(`crates/greenlift/src/cli/programme/drive/reads.rs:274`). On Windows
`Path::join` adds a `\`, so the line quotes the `--git-dir` value; the test
expected `/`. The test now joins and quotes as the line does. The mutation that
drops the quoting fails it on unix. The Windows conclusion is read on the
push-to-main run after merge (a PR run skips that job).
Left open: the `git --git-dir=` command `origins_line` prints keeps POSIX
single quotes, which `cmd.exe` passes through to git.
Plan: docs/plans/2026-12-29-repair-windows-origins-line.md.
