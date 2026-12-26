+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# Repair red main: lint and test (windows-latest) since 20d075c5b

## Question

Main has been red since 20d075c5b3fdccf49824306045fa9ca95e828c83 (merge of PR
#1447). The red jobs are `lint (fmt, clippy -D warnings)` and
`test (windows-latest)`. Failing run:
https://github.com/fredericrous/relais/actions/runs/51909783249 (CI, conclusion
`failure`). The lint job is
https://github.com/fredericrous/relais/actions/runs/51909783249/job/160492238890
and the windows job is
https://github.com/fredericrous/relais/actions/runs/51909783249/job/160492313429.
Why do `cargo fmt --check` or `clippy -D warnings` and the Windows test fail at
that commit, and what turns main green?

## Look at

- `gh run view 51909783249 --repo fredericrous/relais --log-failed` for both
  failed jobs: the fmt or clippy diagnostic, and the test name and panic.
- The diff of 20d075c5b (PR #1447) against its parent, for what first reached
  the lint and the Windows test.

## Answer looks like

A PR that makes `lint (fmt, clippy -D warnings)` and `test (windows-latest)`
pass on main, with the cause named from the failed-job logs. The job
`conclusion` is read from the run, not from `--exit-status`. If one job is a
flake, its own ticket is filed.

## Resolution

gist: `lint` was already green (55318beb55 gated `migrate` tests to unix); the Windows job failed on `fleet_claim`'s `next:` assertion, fixed so the test pins the quoted path.

Cause, from the failed-job logs. Run 51909783249 failed in `migrate/tests.rs`
(unix-only `prime_script` outside a cfg block, E0425); commit 55318beb55 had
already gated that module to unix, so both `lint` and that error are gone on
current main. The later Windows failures (runs 51998076691, 51999335287,
52000860299) are `a_shared_state_with_no_shared_key_is_refused_with_the_next_command`
at `crates/greenlift/tests/fleet_claim.rs:339`: production prints
`git -C 'C:\...' remote add origin <url>` (`shell_quote`, single quotes for any
path with a backslash), the test expected the raw path. The test now uses a
`check out` directory and asserts the quoted form, so it holds on every
platform; reproduced failing-before with `TMPDIR="/tmp/q t"`.
The PR's CI skips the Windows jobs (`rnd` mode); `test (windows-latest)`'s
conclusion is read on the push-to-main run after merge.
Plan: docs/plans/2026-12-26-repair-windows-prime-script.md.
